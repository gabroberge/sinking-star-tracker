//! Binary reading shared by the save parsers and the game data pipeline.
pub mod blob;
pub mod reader;

pub use blob::{BlobDecoder, BlobError, DecodedBlob, DecodedField, FieldValue};
pub use reader::{ReadError, ReadResult, Reader};
