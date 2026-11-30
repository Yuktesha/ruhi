pub mod manager;
pub mod mmap_core;

pub use manager::{LexiconEntry, LexiconManager, WatchedLexiconFile};
pub use mmap_core::{CoreLexiconMmap, LexiconEntryView};
