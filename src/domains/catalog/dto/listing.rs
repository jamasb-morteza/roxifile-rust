use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct VerifiedFile {
    pub(in crate::domains::catalog) id: String,
    pub(in crate::domains::catalog) name: String,
    pub(in crate::domains::catalog) size_bytes: String,
    pub(in crate::domains::catalog) original_name: String,
    pub(in crate::domains::catalog) extension: Option<String>,
    pub(in crate::domains::catalog) mime_type: String,
    pub(in crate::domains::catalog) mime_source: String,
    pub(in crate::domains::catalog) created_at_unix: String,
    pub(in crate::domains::catalog) updated_at_unix: String,
    pub(in crate::domains::catalog) sha256: String,
    pub(in crate::domains::catalog) verified_at_unix: String,
    pub(in crate::domains::catalog) provider: &'static str,
    pub(in crate::domains::catalog) directory_id: Option<String>,
    pub(in crate::domains::catalog) trashed: bool,
    pub(in crate::domains::catalog) favorite: bool,
    pub(in crate::domains::catalog) tags: Vec<String>,
    pub(in crate::domains::catalog) metadata_revision: String,
    pub(in crate::domains::catalog) current_version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::domains::catalog) original_location: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct Folder {
    pub(in crate::domains::catalog) id: String,
    pub(in crate::domains::catalog) name: String,
    pub(in crate::domains::catalog) parent_id: Option<String>,
    pub(in crate::domains::catalog) trashed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::domains::catalog) original_location: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct Page<T> {
    pub(in crate::domains::catalog) data: Vec<T>,
    pub(in crate::domains::catalog) next_cursor: Option<String>,
}

#[laravel::query]
pub struct Cursor {
    pub(in crate::domains::catalog) before: Option<String>,
    pub(in crate::domains::catalog) directory: Option<String>,
    pub(in crate::domains::catalog) trash: Option<String>,
    pub(in crate::domains::catalog) trash_scope: Option<String>,
    pub(in crate::domains::catalog) collection: Option<String>,
}
pub(in crate::domains::catalog) fn positive(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
        .ok_or_else(|| laravel::abort_with(400, "Invalid catalog identifier."))
}
#[derive(Clone, Copy)]
pub(crate) struct Listing {
    pub(in crate::domains::catalog) before: i64,
    pub(in crate::domains::catalog) directory: Option<i64>,
    pub(in crate::domains::catalog) trash: bool,
    pub(in crate::domains::catalog) collection: Option<Collection>,
    pub(in crate::domains::catalog) global_trash: bool,
}
impl Listing {
    pub(crate) fn for_api(before: Option<i64>, directory: Option<i64>, trash: bool) -> Self {
        Self {
            before: before.filter(|v| *v > 0).unwrap_or(i64::MAX),
            directory: directory.filter(|v| *v > 0),
            trash,
            collection: None,
            global_trash: false,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::domains::catalog) enum Collection {
    Favorites,
    Recent,
    Duplicates,
}
impl Collection {
    pub(in crate::domains::catalog) fn as_str(self) -> &'static str {
        match self {
            Self::Favorites => "favorites",
            Self::Recent => "recent",
            Self::Duplicates => "duplicates",
        }
    }
}
impl Cursor {
    pub(in crate::domains::catalog) fn listing(&self) -> laravel::Result<Listing> {
        let before = self.before.as_deref().map(positive).transpose()?.unwrap_or(i64::MAX);
        let directory = self.directory.as_deref().map(positive).transpose()?;
        let trash = match self.trash.as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            _ => return Err(laravel::abort_with(400, "Invalid trash filter.")),
        };
        let collection = match self.collection.as_deref() {
            Some("favorites") => Some(Collection::Favorites),
            Some("recent") => Some(Collection::Recent),
            Some("duplicates") => Some(Collection::Duplicates),
            None => None,
            _ => return Err(laravel::abort_with(400, "Invalid catalog collection.")),
        };
        let global_trash = match self.trash_scope.as_deref() {
            None => false,
            Some("all") if trash && directory.is_none() && collection.is_none() => true,
            _ => return Err(laravel::abort_with(400, "Invalid trash scope.")),
        };
        if collection.is_some() && (directory.is_some() || trash) {
            return Err(laravel::abort_with(400, "Invalid collection scope."));
        }
        Ok(Listing {
            before,
            directory,
            trash,
            collection,
            global_trash,
        })
    }
}
#[derive(Serialize)]
pub(crate) struct Breadcrumb {
    pub(in crate::domains::catalog) id: String,
    pub(in crate::domains::catalog) name: String,
}

pub(in crate::domains::catalog) fn metadata_revision(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0 && n.to_string() == value)
        .ok_or_else(|| laravel::abort_with(422, "Invalid metadata revision."))
}

#[cfg(test)]
mod metadata_tests {
    use super::metadata_revision;

    #[test]
    fn metadata_revision_requires_canonical_nonnegative_bigint() {
        for value in ["", "-1", "-0", "00", "+1", " 1", "9223372036854775808"] {
            assert!(metadata_revision(value).is_err(), "{value}");
        }
        assert_eq!(metadata_revision("0").unwrap(), 0);
        assert_eq!(metadata_revision("9223372036854775807").unwrap(), i64::MAX);
    }
}
