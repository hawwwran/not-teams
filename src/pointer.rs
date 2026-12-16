//! Where the mouse pointer is on the screen, asked of the X server. While files are dragged
//! over the window, winit says only that they hover, not where, so the chat list asks here
//! to show which chat they'd be dropped on. Linux only; elsewhere the position is unknown.

#[cfg(target_os = "linux")]
use x11_dl::xlib;

/// A connection for asking where the pointer is.
#[cfg(target_os = "linux")]
pub struct ScreenPointer {
    x: Option<(xlib::Xlib, *mut xlib::Display)>,
}

#[cfg(target_os = "linux")]
impl ScreenPointer {
    pub fn new() -> ScreenPointer {
        let x = (|| {
            let lib = xlib::Xlib::open().ok()?;
            // SAFETY: plain Xlib call; null means the default display.
            let display = unsafe { (lib.XOpenDisplay)(std::ptr::null()) };
            (!display.is_null()).then_some((lib, display))
        })();
        ScreenPointer { x }
    }

    /// The pointer's position on the screen, in pixels from its top left.
    pub fn position(&self) -> Option<(f32, f32)> {
        let (lib, display) = self.x.as_ref()?;
        let (mut root, mut child) = (0, 0);
        let (mut root_x, mut root_y, mut win_x, mut win_y, mut mask) = (0, 0, 0, 0, 0);
        // SAFETY: a query on the connection opened in new(); every out-pointer is a local.
        let on_screen = unsafe {
            let window = (lib.XDefaultRootWindow)(*display);
            (lib.XQueryPointer)(
                *display,
                window,
                &mut root,
                &mut child,
                &mut root_x,
                &mut root_y,
                &mut win_x,
                &mut win_y,
                &mut mask,
            )
        };
        (on_screen != 0).then_some((root_x as f32, root_y as f32))
    }
}

#[cfg(target_os = "linux")]
impl Drop for ScreenPointer {
    fn drop(&mut self) {
        if let Some((lib, display)) = &self.x {
            // SAFETY: closing the connection opened in new().
            unsafe { (lib.XCloseDisplay)(*display) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub struct ScreenPointer;

#[cfg(not(target_os = "linux"))]
impl ScreenPointer {
    pub fn new() -> ScreenPointer {
        ScreenPointer
    }

    pub fn position(&self) -> Option<(f32, f32)> {
        None
    }
}
