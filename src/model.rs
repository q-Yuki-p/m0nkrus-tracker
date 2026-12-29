//! Plain data types shared by the UI, the network layer and the cache.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppVendor {
    Adobe,
    Autodesk,
}

#[derive(Clone, Debug)]
pub struct OnlineFoundApp {
    pub vendor: AppVendor,
    pub version: String,
    pub name: String,
    pub magnet: String,
    pub posted_at: u64,
}

#[derive(Clone, Debug)]
pub struct LocalFoundApp {
    pub vendor: AppVendor,
    pub version: String,
    pub name: String,
    pub newest_online: Option<OnlineFoundApp>,
    /// True when at least one online entry matches this app's name, newer or not.
    pub listed_online: bool,
}
