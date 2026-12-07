//! Voice activity in the model worker (add-model-runtime 5.2a, design.md R10): the editor no longer loads ONNX Runtime
//! for dead-air detection and Find speakers; the Silero model runs in `ove model-worker`.
//!
//! Always run: a worker that cannot load the runtime reports "runtime not installed" (`model.runtimeMissing`).
//!
//! Ignored (they need the real runtime and model; nothing is downloaded):
//! - `OVE_ONNXRUNTIME_LIB`: the ONNX Runtime library;
//! - `OVE_MODELS_DIR`: a model store with `silero-vad` installed (for example the app e2e store);
//! - `OVE_VAD_FIXTURE`: a speech recording (the 10-minute `two-speakers.wav` from
//!   `tools/speaker-fixture/make-fixture.ps1`).
//!
//! They check that the speech mask and the dead-air ranges through the worker equal the in-process results, that the
//! calling process loads no runtime and returns to its memory before the job, and that a worker killed during the job
//! fails it with a clear message while the next job succeeds. The measured numbers are printed for design.md.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::sync::Arc;

use ove_models::worker::{SharedWorkerSession, WorkerClient};

const OVE: &str = env!("CARGO_BIN_EXE_ove");

#[test]
fn a_worker_without_the_runtime_reports_runtime_missing() {
    let dir = tempfile::tempdir().unwrap();
    let client = Arc::new(
        WorkerClient::new(OVE, &["model-worker"])
            .env("OVE_ONNXRUNTIME_LIB", &dir.path().join("no-such-runtime.dll").to_string_lossy())
            .env("OVE_MODELS_DIR", &dir.path().to_string_lossy()),
    );
    let mut s = SharedWorkerSession::new(client.clone(), &dir.path().join("silero_vad.onnx"));
    let e =
        ove_models::infer::Session::run(&mut s, &[ove_models::infer::Tensor::f32("x", &[1], vec![0.0])]).unwrap_err();
    assert_eq!(e.code(), "model.runtimeMissing", "{e}");
    assert!(e.to_string().contains("runtime not installed"), "{e}");
    // Built-in models still run in that worker.
    let out = client.run("builtin:echo", &[ove_models::infer::Tensor::f32("x", &[1], vec![2.0])]).unwrap();
    assert_eq!(out[0].as_f32(), Some(&[2.0f32][..]));
}

#[cfg(feature = "media")]
mod real {
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use ove_models::infer::Backend;
    use ove_transcribe::deadair::{DeadAirOptions, detect};
    use ove_transcribe::vad::{SpeechMask, THRESHOLD, onnx_mask};
    use serde_json::{Value, json};

    use super::*;

    fn var(k: &str) -> PathBuf {
        PathBuf::from(std::env::var_os(k).unwrap_or_else(|| panic!("set {k} (see the file header)")))
    }

    /// The installed voice-activity model in `OVE_MODELS_DIR`.
    fn vad_model() -> PathBuf {
        let store = ove_models::Store::open(var("OVE_MODELS_DIR"));
        store.installed_paths(ove_models::manifest::VAD_ID).expect("silero-vad installed in OVE_MODELS_DIR")[0].clone()
    }

    fn samples(path: &Path) -> Vec<f32> {
        let mut x = Vec::new();
        ove_transcribe::levels::decode(path, &mut |c| x.extend_from_slice(c)).unwrap();
        x
    }

    fn in_process(model: &Path, x: &[f32]) -> (SpeechMask, f64) {
        let t = Instant::now();
        let backend = ove_models::onnx::OnnxBackend::load(&var("OVE_ONNXRUNTIME_LIB")).unwrap().with_threads(1);
        let mut session = backend.load(model).unwrap();
        let m = onnx_mask(session.as_mut(), x).unwrap();
        (m, t.elapsed().as_secs_f64())
    }

    fn ranges(d: &ove_transcribe::deadair::DeadAir) -> Vec<(f64, f64)> {
        d.ranges.iter().map(|(a, b)| (*a as f64 / 1e6, *b as f64 / 1e6)).collect()
    }

    /// A library with one project "Talk" holding the fixture as one audio clip (content id `cid_talk`).
    fn project(dir: &Path, wav: &Path, seconds: f64) -> PathBuf {
        let lib = dir.join("lib");
        let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
        let mut p = library.create("Talk").unwrap();
        let ops: Vec<ove_core::ops::Op> = serde_json::from_value(json!([
            {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 0, "type": "video"}},
            {"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": seconds, "hasAudio": true}},
             "entry": {"mediaId": "m", "nativePath": wav.to_string_lossy(), "ownedByBundle": false, "contentId": "cid_talk"}},
            {"op": "addItem", "item": {"id": "v", "trackId": "t_main", "type": "audio", "startTime": 0, "endTime": seconds, "mediaItemId": "m"}}
        ]))
        .unwrap();
        p.apply(ops, ove_core::revision::Source::Gui, None).unwrap();
        p.close().unwrap();
        lib
    }

    /// `detect_silence` in speech mode through the shipped `ove` (its voice activity runs in its model worker).
    fn tool_dead_air(lib: &Path) -> (Value, f64) {
        use std::io::{BufRead, Write};
        let mut child = std::process::Command::new(OVE)
            .arg("--library")
            .arg(lib)
            .arg("mcp")
            .env_remove("OVE_LIBRARY")
            .env("OVE_MCP_HOLD_MS", "0")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "detect_silence", "arguments": {"project": "Talk", "media": "m", "mode": "speech"}}});
        let t = Instant::now();
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        out.read_line(&mut reply).unwrap();
        let secs = t.elapsed().as_secs_f64();
        let _ = child.kill();
        let _ = child.wait();
        let r: Value = serde_json::from_str(&reply).unwrap_or_else(|e| panic!("{e}: {reply}"));
        assert_eq!(r["result"]["isError"], false, "{r}");
        (r["result"]["structuredContent"].clone(), secs)
    }

    #[test]
    #[ignore = "needs OVE_ONNXRUNTIME_LIB, OVE_MODELS_DIR with silero-vad and OVE_VAD_FIXTURE (see the file header)"]
    fn voice_activity_and_dead_air_through_the_worker_equal_the_in_process_results() {
        let wav = var("OVE_VAD_FIXTURE");
        let model = vad_model();
        let x = samples(&wav);
        let seconds = x.len() as f64 / 16_000.0;

        let (a, inproc_s) = in_process(&model, &x);
        let client = Arc::new(WorkerClient::new(OVE, &["model-worker"]));
        let t = Instant::now();
        let mut s = SharedWorkerSession::new(client.clone(), &model);
        let b = onnx_mask(&mut s, &x).unwrap();
        let cold_s = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let b2 = onnx_mask(&mut s, &x).unwrap();
        let warm_s = t.elapsed().as_secs_f64();
        client.shutdown();

        assert_eq!(a.probs.len(), b.probs.len());
        let max_diff = a.probs.iter().zip(&b.probs).map(|(p, q)| (p - q).abs()).fold(0f32, f32::max);
        assert!(max_diff <= 1e-5, "speech probabilities differ by {max_diff}");
        assert_eq!(b.probs, b2.probs, "two runs in the worker agree exactly");
        let diff = a.compare(&b, THRESHOLD);
        assert_eq!(diff.differing, 0, "{diff:?}");
        assert_eq!(a.ranges(THRESHOLD), b.ranges(THRESHOLD));

        // Dead air from both masks, and from the tool itself (no cached mask: it runs the worker).
        let env = ove_transcribe::levels::measure(&wav).unwrap();
        let duration = env.db.len() as i64 * env.cell_us;
        let opts = DeadAirOptions::default();
        let (da, db) = (detect(&a, &env, duration, opts), detect(&b, &env, duration, opts));
        assert_eq!(ranges(&da), ranges(&db));
        assert!(!da.ranges.is_empty(), "the fixture has pauses");
        let dir = tempfile::tempdir().unwrap();
        let lib = project(dir.path(), &wav, seconds);
        let (r, tool_s) = tool_dead_air(&lib);
        let got: Vec<(f64, f64)> = r["media"][0]["ranges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| (v["start"].as_f64().unwrap(), v["end"].as_f64().unwrap()))
            .collect();
        assert_eq!(got, ranges(&da), "detect_silence (speech) through the worker");
        eprintln!(
            "{seconds:.1} s of audio, {} cells, max probability difference {max_diff:e}, {} speech runs, {} dead-air \
             ranges; in process (runtime + model load + run, 1 thread) {inproc_s:.2} s; worker cold (start + load + \
             run) {cold_s:.2} s, warm {warm_s:.2} s; `ove audio silence` (decode, levels, worker) {tool_s:.2} s",
            a.probs.len(),
            a.ranges(THRESHOLD).len(),
            da.ranges.len()
        );
    }

    /// The private bytes of this process, and whether ONNX Runtime is loaded in it.
    #[cfg(windows)]
    fn process_state() -> (f64, bool) {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let name: Vec<u16> = "onnxruntime.dll".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `PROCESS_MEMORY_COUNTERS_EX` is a plain C struct of integers, valid when zeroed; its size is set in
        // `cb` and `GetProcessMemoryInfo` writes at most that many bytes. The pseudo-handle of the current process
        // needs no closing. `name` is a NUL-terminated UTF-16 string that lives for the call, and
        // `GetModuleHandleW` takes no reference on the module.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb), 0);
            (c.PrivateUsage as f64 / 1048576.0, !GetModuleHandleW(name.as_ptr()).is_null())
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs OVE_ONNXRUNTIME_LIB, OVE_MODELS_DIR with silero-vad and OVE_VAD_FIXTURE (see the file header)"]
    fn the_calling_process_loads_no_runtime_and_keeps_its_memory() {
        ove_tools::tools::search::set_worker_program(PathBuf::from(OVE));
        let wav = var("OVE_VAD_FIXTURE");
        let doc = ove_core::Document::new("p", "Talk", 0);
        let bundle = tempfile::tempdir().unwrap();
        // Warm up what any first media call loads (FFmpeg, decoders), so the numbers below are the job's own.
        let mut n = 0usize;
        ove_transcribe::levels::decode(&wav, &mut |c| n += c.len()).unwrap();
        let (before, loaded) = process_state();
        assert!(!loaded, "no runtime before the job");
        let t = Instant::now();
        let m = ove_tools::tools::deadair::speech_mask(bundle.path(), &doc, &wav, "m").unwrap();
        let job_s = t.elapsed().as_secs_f64();
        let (after, loaded) = process_state();
        assert!(!loaded, "ONNX Runtime was loaded in the calling process");
        let worker = ove_tools::tools::search::shared_worker();
        assert!(worker.is_running(), "the job ran in the worker");
        worker.shutdown();
        let (idle, _) = process_state();
        eprintln!(
            "speech mask of {} cells in {job_s:.2} s; calling process private bytes: before {before:.1} MB, after \
             {after:.1} MB (+{:.1}), after the worker exit {idle:.1} MB",
            m.probs.len(),
            after - before
        );
        assert!(after - before <= 50.0, "the calling process grew {:.1} MB", after - before);
    }

    #[cfg(windows)]
    fn kill(pid: u32) {
        let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
    }

    #[cfg(not(windows))]
    fn kill(pid: u32) {
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).output();
    }

    #[test]
    #[ignore = "needs OVE_ONNXRUNTIME_LIB, OVE_MODELS_DIR with silero-vad and OVE_VAD_FIXTURE (see the file header)"]
    fn a_worker_killed_during_voice_activity_fails_the_job_and_the_next_job_succeeds() {
        let wav = var("OVE_VAD_FIXTURE");
        let model = vad_model();
        let x = samples(&wav);
        let client = Arc::new(WorkerClient::new(OVE, &["model-worker"]));
        let killer = {
            let c = client.clone();
            std::thread::spawn(move || {
                let t = Instant::now();
                while c.pid() == 0 && t.elapsed().as_secs() < 30 {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
                kill(c.pid());
            })
        };
        let mut s = SharedWorkerSession::new(client.clone(), &model);
        let e = onnx_mask(&mut s, &x).unwrap_err();
        killer.join().unwrap();
        let msg = e.to_string();
        eprintln!("killed worker: {msg}");
        assert!(
            msg.contains("voice activity failed") && msg.contains("the model worker stopped during the job"),
            "{msg}"
        );
        // The next job starts a new worker.
        let m = onnx_mask(&mut s, &x[..16_000 * 10]).unwrap();
        assert_eq!(m.probs.len(), 10 * 16_000 / 512 + 1);

        // A model file that is missing in the worker fails the job and keeps the worker.
        let pid = client.pid();
        let mut gone = SharedWorkerSession::new(client.clone(), &model.with_file_name("missing.onnx"));
        let e = onnx_mask(&mut gone, &x[..16_000]).unwrap_err().to_string();
        eprintln!("missing model: {e}");
        assert!(e.contains("voice activity failed") && e.contains("missing.onnx"), "{e}");
        assert_eq!(client.pid(), pid);
        assert!(client.is_running());
    }
}
