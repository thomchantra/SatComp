//! Chain::new: heap bytes and time (spec 21.8, ten engines allocated up front).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
struct Count;
static BYTES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        BYTES.fetch_add(l.size(), Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        BYTES.fetch_sub(l.size(), Ordering::Relaxed);
        System.dealloc(p, l)
    }
}
#[global_allocator]
static A: Count = Count;
fn main() {
    for sr in [48000.0, 96000.0] {
        let b0 = BYTES.load(Ordering::Relaxed);
        let t = std::time::Instant::now();
        let c = satverb_dsp::chain::Chain::new(sr);
        let dt = t.elapsed();
        println!("sr {sr}: {:.1} MB, {:.2} ms", (BYTES.load(Ordering::Relaxed) - b0) as f64 / 1e6, dt.as_secs_f64() * 1e3);
        drop(c);
    }
}
