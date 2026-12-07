// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// mimalloc instead of the system allocator: on Windows the system heap made projection print and apply about
// 4× slower than on Linux (5,000 items: print 122 ms → 24 ms, check + apply 204 ms → 50 ms).
// Debug builds (the app e2e runs) count live bytes for the memory diagnostics (`ove_desktop_lib::heap`).
#[cfg(not(debug_assertions))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(debug_assertions)]
#[global_allocator]
static GLOBAL: ove_desktop_lib::heap::Counting = ove_desktop_lib::heap::Counting;

fn main() -> std::process::ExitCode {
    #[cfg(debug_assertions)]
    ove_desktop_lib::heap::counting_installed();
    ove_desktop_lib::run()
}
