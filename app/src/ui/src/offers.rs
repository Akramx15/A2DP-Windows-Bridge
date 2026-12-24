//! What this system has of the things a screen can offer. A view asks here
//! (`host::offers(cx)`), not which system it is: a row, a tab or a dialog
//! whose thing is not there stays away. Each system's own list is in its
//! os/*/system.rs.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// The core's tray icon: a window can go there, and comes back from it
    pub tray: bool,
    /// The application has a menu bar and stays in the Dock without a window
    /// until the user quits it
    pub menu_bar: bool,
}

impl Offers {
    /// Everything Windows has
    pub const WINDOWS: Offers = Offers { tray: true, menu_bar: false };

    /// None of it: the other systems so far
    #[cfg_attr(windows, allow(dead_code))]
    pub const PORTABLE: Offers = Offers { tray: false, menu_bar: cfg!(target_os = "macos") };
}
