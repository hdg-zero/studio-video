//! What the two front-ends share, the desktop application (`chronophone-app`) and the web UI
//! served by `chronophone-server`: the projects (detail, capsule, media), the job queue, file
//! watching and the live preview. Nothing here knows about HTTP or about a widget toolkit.

pub mod jobs;
pub mod preview;
pub mod projects;
pub mod watch;
