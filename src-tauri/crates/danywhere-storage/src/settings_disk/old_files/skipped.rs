//! The fields of the settings that `AppSettings` leaves out of the
//! bindings, for `model.rs`. `settings-files/make.sh` puts a file of the
//! same name beside `model.rs` when it runs an older version, which has
//! none of these fields: there it is empty.

use specta::datatype::DataType;
use specta::TypeCollection;

/// Each such field by its name in the file, with the type it holds.
pub fn fields(collection: &mut TypeCollection) -> Vec<(String, DataType)> {
    danywhere_core::workflow::skipped_fields(collection)
        .into_iter()
        .map(|(name, ty)| (name.to_string(), ty))
        .collect()
}
