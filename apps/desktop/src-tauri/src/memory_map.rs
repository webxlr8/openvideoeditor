//! Where this process's committed memory is, by kind of region (for the memory diagnostics, VMMap-style): images
//! (writable pages of loaded modules), mapped sections, the native heaps (the C runtime's, so FFmpeg's, and WebView2's
//! host side), mimalloc (the Rust heap), thread stacks, and other private memory (the GPU driver and anything that
//! allocates pages directly), with its largest allocations. Windows only; elsewhere an empty object.

use serde_json::Value;

/// The breakdown as JSON: megabytes per kind, and the largest allocations of "other" and of images.
pub fn breakdown() -> Value {
    #[cfg(windows)]
    {
        imp::breakdown()
    }
    #[cfg(not(windows))]
    {
        serde_json::json!({})
    }
}

#[cfg(windows)]
mod imp {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{Value, json};
    use windows::Win32::Foundation::{HANDLE, HMODULE};
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows::Win32::System::Memory::{
        GetProcessHeaps, HeapLock, HeapUnlock, HeapWalk, MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE,
        MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READWRITE,
        PAGE_WRITECOPY, PROCESS_HEAP_ENTRY, VirtualQuery,
    };

    const MB: f64 = 1048576.0;

    fn query(addr: usize) -> Option<MEMORY_BASIC_INFORMATION> {
        let mut m = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: `m` is a valid out-buffer of the size passed; VirtualQuery only reads this process's page tables.
        let n =
            unsafe { VirtualQuery(Some(addr as *const _), &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
        (n != 0).then_some(m)
    }

    /// Allocation bases of every region the native heaps own (their segments and their large blocks).
    fn heap_bases() -> BTreeSet<usize> {
        let mut bases = BTreeSet::new();
        // SAFETY: the first call only counts the heaps; the second fills a buffer of that size. Each heap is locked
        // while it is walked, and `entry` starts zeroed (lpData null) as HeapWalk requires; the walk only reads.
        unsafe {
            let n = GetProcessHeaps(&mut []) as usize;
            let mut heaps = vec![HANDLE::default(); n];
            let got = (GetProcessHeaps(&mut heaps) as usize).min(n);
            for h in &heaps[..got] {
                if HeapLock(*h).is_err() {
                    continue;
                }
                let mut entry = PROCESS_HEAP_ENTRY::default();
                let mut known = (0usize, 0usize);
                while HeapWalk(*h, &mut entry).is_ok() {
                    let p = entry.lpData as usize;
                    if p >= known.0 && p < known.1 {
                        continue;
                    }
                    if let Some(m) = query(p) {
                        bases.insert(m.AllocationBase as usize);
                        known = (m.BaseAddress as usize, m.BaseAddress as usize + m.RegionSize);
                    }
                }
                let _ = HeapUnlock(*h);
            }
        }
        bases
    }

    fn module_name(base: usize) -> String {
        let mut buf = [0u16; 512];
        // SAFETY: an image region's allocation base is its module handle; the buffer is valid for its length.
        let n = unsafe { GetModuleFileNameW(Some(HMODULE(base as *mut _)), &mut buf) } as usize;
        let path = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        path.rsplit(['\\', '/']).next().unwrap_or("?").to_string()
    }

    fn writable(p: windows::Win32::System::Memory::PAGE_PROTECTION_FLAGS) -> bool {
        let p = p.0 & 0xff;
        [PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY].iter().any(|f| f.0 == p)
    }

    #[derive(Default)]
    struct Alloc {
        committed: usize,
        reserved: usize,
        guard: bool,
        mimalloc: bool,
        kind: u32,
    }

    pub fn breakdown() -> Value {
        let heaps = heap_bases();
        // Every allocation (by base): committed bytes, reserved size, a guard page (a thread stack), and its type.
        let mut allocs: BTreeMap<usize, Alloc> = BTreeMap::new();
        let mut addr = 0usize;
        while let Some(m) = query(addr) {
            let base = m.AllocationBase as usize;
            if base != 0 {
                let a = allocs.entry(base).or_default();
                a.reserved += m.RegionSize;
                a.kind = m.Type.0;
                if m.State == MEM_COMMIT {
                    // Images and mapped sections are charged for their writable (copy-on-write) pages only.
                    if m.Type == MEM_PRIVATE || writable(m.Protect) {
                        a.committed += m.RegionSize;
                    }
                    if m.Protect.0 & PAGE_GUARD.0 != 0 {
                        a.guard = true;
                    }
                    if m.Type == MEM_PRIVATE && !a.mimalloc && crate::heap::owns(m.BaseAddress as usize) {
                        a.mimalloc = true;
                    }
                }
            }
            let next = m.BaseAddress as usize + m.RegionSize;
            if next <= addr {
                break;
            }
            addr = next;
        }
        let mut totals: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        let mut other: Vec<(usize, usize, usize)> = Vec::new();
        let mut images: Vec<(usize, String)> = Vec::new();
        for (&base, a) in &allocs {
            if a.committed == 0 {
                continue;
            }
            let kind = if a.kind == MEM_IMAGE.0 {
                images.push((a.committed, module_name(base)));
                "image (writable pages)"
            } else if a.kind == MEM_MAPPED.0 {
                "mapped sections"
            } else if heaps.contains(&base) {
                "native heaps (C runtime, FFmpeg, WebView2 host)"
            } else if a.guard {
                "thread stacks"
            } else if a.mimalloc {
                "mimalloc (Rust heap and its free pages)"
            } else {
                other.push((a.committed, a.reserved, base));
                "other private (GPU driver, direct page allocations)"
            };
            let t = totals.entry(kind).or_default();
            t.0 += a.committed;
            t.1 += 1;
        }
        other.sort_by_key(|o| std::cmp::Reverse(o.0));
        images.sort_by_key(|i| std::cmp::Reverse(i.0));
        let round = |b: usize| (b as f64 / MB * 10.0).round() / 10.0;
        json!({
            "committedMb": totals.iter().map(|(k, (b, n))| (k.to_string(), json!({"mb": round(*b), "allocations": n}))).collect::<serde_json::Map<_, _>>(),
            "totalMb": round(totals.values().map(|t| t.0).sum()),
            "largestOther": other.iter().take(12).map(|(c, r, b)| json!({"committedMb": round(*c), "reservedMb": round(*r), "base": format!("{b:#x}")})).collect::<Vec<_>>(),
            "largestImages": images.iter().take(12).map(|(c, n)| json!({"module": n, "committedMb": round(*c)})).collect::<Vec<_>>(),
        })
    }
}
