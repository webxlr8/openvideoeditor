//! The shared GPU device (`GpuContext::shared`): the viewer and the compositor use one device, it closes when nobody
//! uses it, and a lost device is replaced once for both. Runs on any adapter (WARP or lavapipe is fine); skipped with
//! a message when none exists, unless `OVE_REQUIRE_GPU=1`.
//!
//! One test function: the shared device is process-wide, so parallel tests would see each other's contexts.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_gpu::GpuContext;

#[test]
fn one_shared_device_closed_when_unused_and_replaced_once_after_a_loss() {
    let a = match GpuContext::shared() {
        Ok(c) => c,
        Err(e) if std::env::var_os("OVE_REQUIRE_GPU").is_some() => panic!("no GPU: {e}"),
        Err(e) => {
            eprintln!("SKIPPED: no GPU adapter available ({e})");
            return;
        }
    };
    eprintln!("adapter: {}", a.summary());

    // A second user gets the same device.
    let b = GpuContext::shared().unwrap();
    assert!(a.device == b.device, "one device for both users");

    // Lost for one is lost for both; the first to recreate replaces it, the second takes the replacement.
    a.simulate_device_loss();
    assert!(b.is_lost(), "the loss is seen by every user of the device");
    let a2 = a.recreate(None).unwrap();
    assert!(!a2.is_lost());
    assert_eq!(a2.generation, a.generation + 1);
    let b2 = b.recreate(None).unwrap();
    assert!(a2.device == b2.device, "the second user takes the first user's replacement");
    let c = GpuContext::shared().unwrap();
    assert!(c.device == a2.device, "new users get the replacement");

    // Once every user has gone, the next call opens a fresh device.
    let old = c.device.clone();
    drop((a, b, a2, b2, c));
    let d = GpuContext::shared().unwrap();
    assert!(d.device != old, "the device nobody used is no longer handed out: a new one is opened");
    assert_eq!(d.generation, 0);
}
