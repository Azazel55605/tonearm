use serde_json::Value;

use crate::{Create, Edit, Entries, Error, Order, Tracks};

/// Only these API paths can receive a request from the native playlist bridge.
#[derive(Clone, Copy, Debug)]
pub enum Route<'a> {
    List,
    Get(&'a str),
    Create,
    Edit(&'a str),
    Add(&'a str),
    Remove(&'a str),
    Reorder(&'a str),
    Delete(&'a str),
}

impl<'a> Route<'a> {
    /// # Errors
    /// Rejects unknown endpoints, methods and noncanonical relative paths.
    pub fn parse(method: &str, path: &'a str) -> Result<Self, Error> {
        let segments: Vec<_> = path.split('/').collect();
        if let Some(id) = segments.get(1)
            && (id.is_empty()
                || matches!(*id, "." | "..")
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b)))
        {
            return Err(Error::Route);
        }
        Ok(match (method, segments.as_slice()) {
            ("GET", ["playlists"]) => Self::List,
            ("POST", ["playlists"]) => Self::Create,
            ("GET", ["playlists", id]) => Self::Get(id),
            ("PATCH", ["playlists", id]) => Self::Edit(id),
            ("DELETE", ["playlists", id]) => Self::Delete(id),
            ("POST", ["playlists", id, "tracks"]) => Self::Add(id),
            ("POST", ["playlists", id, "tracks", "remove"]) => Self::Remove(id),
            ("PUT", ["playlists", id, "order"]) => Self::Reorder(id),
            _ => return Err(Error::Route),
        })
    }

    /// # Errors
    /// Returns a validation error when a write has a malformed or missing body.
    pub fn request(self, body: Option<Value>) -> Result<Request<'a>, Error> {
        let body = body.unwrap_or(Value::Null);
        Ok(match self {
            Self::List => Request::List,
            Self::Get(id) => Request::Get(id),
            Self::Delete(id) => Request::Change(id, Change::Delete),
            Self::Create => Request::Create(serde_json::from_value(body)?),
            Self::Edit(id) => Request::Change(id, Change::Edit(serde_json::from_value(body)?)),
            Self::Add(id) => Request::Change(id, Change::Add(serde_json::from_value(body)?)),
            Self::Remove(id) => Request::Change(id, Change::Remove(serde_json::from_value(body)?)),
            Self::Reorder(id) => {
                Request::Change(id, Change::Reorder(serde_json::from_value(body)?))
            }
        })
    }
}

#[derive(Debug)]
pub enum Request<'a> {
    List,
    Get(&'a str),
    Create(Create),
    Change(&'a str, Change),
}

#[derive(Debug)]
pub enum Change {
    Edit(Edit),
    Add(Tracks),
    Remove(Entries),
    Reorder(Order),
    Delete,
}
