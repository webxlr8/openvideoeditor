//! Compositing backends (design D1). The renderer evaluates the timeline and orders layers; a backend holds the
//! images and runs the four pixel operations on them: draw a layer, apply a grade (the basic adjustments or a baked
//! lattice), apply an effect, and run a transition (mask and post effect).
//!
//! Images live inside the backend and are named by [`Tex`] handles, so a GPU backend keeps them as textures between
//! operations. [`Backend::cpu`] runs a CPU function on an image: on the CPU backend that is a plain call, and a GPU
//! backend reads the image back, runs the function and uploads the result. Every operation has a default that uses
//! it with the CPU code, so a backend only overrides what it does natively and every project stays renderable.
//!
//! [`CpuBackend`] is the reference (the "oracle"): its output is what the parity tests compare other backends with.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::canvas::{self, DrawParams, Place, Rgba};
use crate::color::{Lut, apply_lut};
use crate::eval::Grade;
use crate::transitions::TransState;

/// Pixels being read back from a backend ([`Backend::read_later`]): the backend goes on with other work, and the
/// pixels are waited for when needed, on any thread.
pub trait PendingRead: Send {
    /// The image size.
    fn size(&self) -> (u32, u32);
    /// How the pixels are laid out: RGBA, or NV12 when the read was made with [`Backend::read_later_nv12`].
    fn layout(&self) -> ReadLayout {
        ReadLayout::Rgba
    }
    /// Waits for the pixels and gives them to `f` as `h` rows of `stride` bytes (each row starts with `w` RGBA
    /// pixels; `stride` ≥ 4·`w`). A failed read gives transparent black.
    fn with_pixels(self: Box<Self>, f: &mut dyn FnMut(&[u8], usize));
    /// Waits for the pixels as an image.
    fn into_rgba(self: Box<Self>) -> Rgba {
        let (w, h) = self.size();
        let row = w as usize * 4;
        let mut out = Rgba::new(w, h);
        self.with_pixels(&mut |data, stride| {
            for (y, dst) in out.data.chunks_exact_mut(row.max(1)).enumerate().take(h as usize) {
                if let Some(src) = data.get(y * stride..y * stride + row) {
                    dst.copy_from_slice(src);
                }
            }
        });
        out
    }
}

/// The layout of pixels read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadLayout {
    /// `h` rows of straight-alpha RGBA.
    Rgba,
    /// BT.709 limited-range Y'CbCr 4:2:0: `h` rows of luma, then `h / 2` rows of interleaved Cb and Cr, `stride`
    /// bytes each (the alpha is ignored; the canvas is opaque).
    Nv12,
}

/// Pixels that are already in memory.
pub struct Ready(pub Arc<Rgba>);

impl PendingRead for Ready {
    fn size(&self) -> (u32, u32) {
        (self.0.w, self.0.h)
    }
    fn with_pixels(self: Box<Self>, f: &mut dyn FnMut(&[u8], usize)) {
        f(&self.0.data, self.0.w as usize * 4);
    }
    fn into_rgba(self: Box<Self>) -> Rgba {
        Arc::try_unwrap(self.0).unwrap_or_else(|a| (*a).clone())
    }
}

/// An image held by a backend. Valid until [`Backend::release`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tex(pub u32);

/// The compositing operations the renderer needs. Pixel formats and rounding follow the CPU backend: straight-alpha
/// RGBA, 8 bits per channel between operations.
pub trait Backend: Send {
    /// `"cpu"` or `"gpu"`.
    fn name(&self) -> &'static str;

    /// A new `w`×`h` image filled with `fill`.
    fn create(&mut self, w: u32, h: u32, fill: [u8; 4]) -> Tex;
    /// An image with the pixels of `img` (the CPU backend shares the buffer until it is changed).
    fn upload(&mut self, img: &Arc<Rgba>) -> Tex;
    /// Images with the pixels of `imgs`, in order (a GPU backend copies them in parallel).
    fn upload_many(&mut self, imgs: &[Arc<Rgba>]) -> Vec<Tex> {
        imgs.iter().map(|img| self.upload(img)).collect()
    }
    /// A copy of the pixels of `t`.
    fn read(&mut self, t: Tex) -> Rgba;
    /// Frees `t`.
    fn release(&mut self, t: Tex);
    /// The size of `t`.
    fn size(&self, t: Tex) -> (u32, u32);
    /// Runs `f` on the pixels of `t` and keeps its changes.
    fn cpu(&mut self, t: Tex, f: &mut dyn FnMut(&mut Rgba));

    /// False once the backend can no longer produce frames (a lost GPU device); the renderer then switches to the
    /// CPU backend.
    fn healthy(&self) -> bool {
        true
    }

    /// Waits until the work handed to the backend so far is done (stage timings; a no-op on the CPU backend).
    fn flush(&mut self) {}

    /// Drops what the backend keeps for the next frames (buffers, spare images); an idle preview gives it back.
    fn trim(&mut self) {}

    /// Starts reading `t` back and returns at once; the pixels are waited for through the result, which may move to
    /// another thread (export converts and encodes one frame while the next is composited). `t` may be released
    /// right after.
    fn read_later(&mut self, t: Tex) -> Box<dyn PendingRead> {
        Box::new(Ready(Arc::new(self.read(t))))
    }

    /// [`Backend::read_later`] converted to NV12 by the backend ([`ReadLayout::Nv12`]); `None` when it does not
    /// convert (the caller converts the RGBA). The GPU backend converts on the GPU: a third of the bytes to read
    /// back and no conversion on the CPU.
    fn read_later_nv12(&mut self, t: Tex) -> Option<Box<dyn PendingRead>> {
        let _ = t;
        None
    }

    /// A copy of `t` as a new image.
    fn copy(&mut self, t: Tex) -> Tex {
        let img = Arc::new(self.read(t));
        self.upload(&img)
    }

    /// Draws `src` onto `dst` (affine placement, crop, corner radius, opacity, blend mode).
    fn draw(&mut self, dst: Tex, src: Tex, place: Place, p: &DrawParams) {
        let s = self.read(src);
        self.cpu(dst, &mut |d| canvas::draw(d, &s, place, p));
    }

    /// Draws all of `src` into the quad `q` of `dst` with a perspective map (text tilt). No backend draws it natively
    /// yet: this default runs the CPU draw (on the GPU backend: read back, draw, upload).
    fn draw_quad(&mut self, dst: Tex, src: Tex, q: [[f64; 2]; 4], p: &DrawParams) {
        let s = self.read(src);
        self.cpu(dst, &mut |d| canvas::draw_quad(d, &s, q, p));
    }

    /// The basic adjustments (`colorGrading`).
    fn grade(&mut self, t: Tex, g: &Grade) {
        self.cpu(t, &mut |img| canvas::grade(img, g));
    }

    /// A baked grade or LUT (a lattice with tetrahedral lookup), mixed by `intensity`.
    fn lut(&mut self, t: Tex, lut: &Arc<Lut>, intensity: f32) {
        self.cpu(t, &mut |img| apply_lut(img, lut, intensity));
    }

    /// Effect `id` with parameter `values`, mixed by `amount`, at item-relative time `time` seconds. False for an
    /// unknown id (the image is left untouched).
    fn effect(&mut self, t: Tex, id: &str, values: &Map<String, Value>, amount: f32, time: f32) -> bool {
        let mut known = false;
        self.cpu(t, &mut |img| known = crate::effects::apply(img, id, values, amount, time));
        known
    }

    /// A transition's reveal mask on a layer's alpha.
    fn transition_mask(&mut self, t: Tex, st: &TransState) {
        if st.has_mask() {
            self.cpu(t, &mut |img| st.apply_mask(img));
        }
    }

    /// Gaussian blur with standard deviation `sigma` canvas pixels (`crate::blur::gaussian`).
    fn blur(&mut self, t: Tex, sigma: f32) {
        if crate::blur::kernel(sigma).is_some() {
            self.cpu(t, &mut |img| crate::blur::gaussian(img, sigma));
        }
    }

    /// `dst = before + (dst − before)·k` (partial-strength adjustment layers).
    fn mix(&mut self, dst: Tex, before: Tex, k: f32) {
        let b = self.read(before);
        self.cpu(dst, &mut |d| mix_back(d, &b, k));
    }

    /// Makes every pixel opaque (alpha 255), keeping the colour.
    fn opaque(&mut self, t: Tex) {
        self.cpu(t, &mut |img| {
            for p in img.data.chunks_exact_mut(4) {
                p[3] = 255;
            }
        });
    }
}

/// Chooses the compositing backend for renders that do not get one passed in (queued exports): set once by the
/// program that can open a GPU (the app, `ove`). It takes the requested choice (`auto`, `cpu`, `gpu`; `None` is
/// the program's default) and returns the backend with a one-line description, or why a forced choice is impossible.
pub type Provider = fn(Option<&str>) -> Result<Provided, String>;

/// A backend with a one-line description of why it was chosen.
pub type Provided = (Box<dyn Backend>, String);

static PROVIDER: std::sync::OnceLock<Provider> = std::sync::OnceLock::new();

/// Installs the process's backend provider (the first call wins).
pub fn set_provider(p: Provider) {
    let _ = PROVIDER.set(p);
}

/// The backend for `choice` from the installed provider; `Ok(None)` (the CPU reference) when there is none or
/// the CPU is asked for.
pub fn provide(choice: Option<&str>) -> Result<Option<Provided>, String> {
    match PROVIDER.get() {
        Some(p) => p(choice).map(Some),
        None if choice.is_some_and(|c| c.eq_ignore_ascii_case("gpu")) => Err("this program has no GPU backend".into()),
        None => Ok(None),
    }
}

/// `dst = before + (dst − before)·k`.
pub fn mix_back(dst: &mut Rgba, before: &Rgba, k: f32) {
    use rayon::prelude::*;
    dst.data.par_iter_mut().zip(before.data.par_iter()).for_each(|(d, b)| {
        *d = (*b as f32 + (*d as f32 - *b as f32) * k).round().clamp(0.0, 255.0) as u8;
    });
}

/// Images stored by handle, with free slots reused.
pub struct Slab<T> {
    items: Vec<Option<T>>,
    free: Vec<u32>,
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Slab { items: Vec::new(), free: Vec::new() }
    }
}

impl<T> Slab<T> {
    pub fn insert(&mut self, v: T) -> Tex {
        match self.free.pop() {
            Some(i) => {
                self.items[i as usize] = Some(v);
                Tex(i)
            }
            None => {
                self.items.push(Some(v));
                Tex(self.items.len() as u32 - 1)
            }
        }
    }

    pub fn get(&self, t: Tex) -> Option<&T> {
        self.items.get(t.0 as usize).and_then(Option::as_ref)
    }

    pub fn get_mut(&mut self, t: Tex) -> Option<&mut T> {
        self.items.get_mut(t.0 as usize).and_then(Option::as_mut)
    }

    pub fn remove(&mut self, t: Tex) -> Option<T> {
        let v = self.items.get_mut(t.0 as usize).and_then(Option::take);
        if v.is_some() {
            self.free.push(t.0);
        }
        v
    }

    /// Images currently held.
    pub fn len(&self) -> usize {
        self.items.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The reference backend: today's CPU compositor on RGBA8 buffers (rows in parallel).
#[derive(Default)]
pub struct CpuBackend {
    images: Slab<Arc<Rgba>>,
}

impl CpuBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Images currently held (tests check that the renderer releases what it creates).
    pub fn held(&self) -> usize {
        self.images.len()
    }

    fn img(&self, t: Tex) -> &Arc<Rgba> {
        static EMPTY: std::sync::OnceLock<Arc<Rgba>> = std::sync::OnceLock::new();
        self.images.get(t).unwrap_or_else(|| EMPTY.get_or_init(|| Arc::new(Rgba::new(0, 0))))
    }
}

impl Backend for CpuBackend {
    fn name(&self) -> &'static str {
        "cpu"
    }

    fn create(&mut self, w: u32, h: u32, fill: [u8; 4]) -> Tex {
        let img = if fill == [0; 4] { Rgba::new(w, h) } else { Rgba::filled(w, h, fill) };
        self.images.insert(Arc::new(img))
    }

    fn upload(&mut self, img: &Arc<Rgba>) -> Tex {
        self.images.insert(img.clone())
    }

    fn read(&mut self, t: Tex) -> Rgba {
        (**self.img(t)).clone()
    }

    fn read_later(&mut self, t: Tex) -> Box<dyn PendingRead> {
        // Shares the buffer: no copy (it is copied only if the image is changed before it is released).
        Box::new(Ready(self.img(t).clone()))
    }

    fn release(&mut self, t: Tex) {
        self.images.remove(t);
    }

    fn size(&self, t: Tex) -> (u32, u32) {
        let i = self.img(t);
        (i.w, i.h)
    }

    fn cpu(&mut self, t: Tex, f: &mut dyn FnMut(&mut Rgba)) {
        if let Some(img) = self.images.get_mut(t) {
            f(Arc::make_mut(img));
        }
    }

    fn copy(&mut self, t: Tex) -> Tex {
        let img = self.img(t).clone();
        self.images.insert(img)
    }

    fn draw(&mut self, dst: Tex, src: Tex, place: Place, p: &DrawParams) {
        let Some(s) = self.images.get(src).cloned() else { return };
        self.cpu(dst, &mut |d| canvas::draw(d, &s, place, p));
    }

    fn mix(&mut self, dst: Tex, before: Tex, k: f32) {
        let Some(b) = self.images.get(before).cloned() else { return };
        self.cpu(dst, &mut |d| mix_back(d, &b, k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slab_reuses_slots() {
        let mut s = Slab::default();
        let a = s.insert(1);
        let b = s.insert(2);
        assert_eq!(s.remove(a), Some(1));
        assert_eq!(s.remove(a), None, "a second release is harmless");
        let c = s.insert(3);
        assert_eq!(c, a);
        assert_eq!((s.get(b), s.get(c), s.len()), (Some(&2), Some(&3), 2));
    }

    #[test]
    fn cpu_backend_shares_until_written() {
        let mut b = CpuBackend::new();
        let src = Arc::new(Rgba::filled(4, 4, [10, 20, 30, 255]));
        let t = b.upload(&src);
        b.cpu(t, &mut |img| img.data[0] = 99);
        assert_eq!(src.data[0], 10, "the uploaded frame is not changed in place");
        assert_eq!(b.read(t).data[0], 99);
        let c = b.copy(t);
        b.opaque(c);
        let canvas = b.create(4, 4, [0, 0, 0, 255]);
        b.draw(canvas, t, Place { cx: 2.0, cy: 2.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &DrawParams::default());
        assert_eq!(b.read(canvas).px(0, 0), [99, 20, 30, 255]);
        for x in [t, c, canvas] {
            b.release(x);
        }
        assert_eq!(b.held(), 0);
    }
}
