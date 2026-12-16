//! The error for query parameters that a query doesn't allow.

use std::fmt;

use laravel::errors::Status;

/// The part of a query string that an [`InvalidQuery`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// The filter parameter, such as `filter[status]`.
    Filter,
    /// The sort parameter.
    Sort,
    /// The include parameter.
    Include,
    /// The fields parameter, such as `fields[orders]`.
    Fields,
    /// The page and `per_page` parameters.
    Pagination,
}

impl fmt::Display for Part {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Filter => "filter",
            Self::Sort => "sort",
            Self::Include => "include",
            Self::Fields => "field",
            Self::Pagination => "pagination",
        })
    }
}

/// A query parameter that the query doesn't allow, or a value it can't use.
///
/// It renders as a `400 Bad Request` whose message names the allowed values:
///
/// ```json
/// {"message": "Requested filter(s) `colour` are not allowed. Allowed filter(s) are `status, total`."}
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Status)]
#[error("{message}")]
#[status(400)]
pub struct InvalidQuery {
    /// The part of the query string that is invalid.
    pub part: Part,
    /// The names the request gave that aren't allowed, if the error is about names.
    pub unknown: Vec<String>,
    /// The names the query allows, if the error is about names.
    pub allowed: Vec<String>,
    /// The message the client sees.
    pub message: String,
}

impl InvalidQuery {
    /// Returns the error for names the request gave that the query doesn't allow.
    #[must_use]
    pub fn not_allowed(part: Part, unknown: Vec<String>, allowed: Vec<String>) -> Self {
        let mut message = format!("Requested {part}(s) `{}` are not allowed.", unknown.join(", "));
        if allowed.is_empty() {
            message.push_str(&format!(" No {part}s are allowed."));
        } else {
            message.push_str(&format!(" Allowed {part}(s) are `{}`.", allowed.join(", ")));
        }

        Self {
            part,
            unknown,
            allowed,
            message,
        }
    }

    /// Returns the error for a value the query can't use, with the message the client sees.
    #[must_use]
    pub fn invalid(part: Part, message: impl Into<String>) -> Self {
        Self {
            part,
            unknown: Vec::new(),
            allowed: Vec::new(),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_lists_the_allowed_names() {
        let error = InvalidQuery::not_allowed(
            Part::Filter,
            vec!["colour".into()],
            vec!["status".into(), "total".into()],
        );

        assert_eq!(
            error.to_string(),
            "Requested filter(s) `colour` are not allowed. Allowed filter(s) are `status, total`."
        );
    }
}
