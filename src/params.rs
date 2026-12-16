//! Reading a request's query string.

use std::convert::Infallible;

use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::http::Request;

use crate::config::QueryBuilderConfig;
use crate::error::{InvalidQuery, Part};

/// A request's query parameters, decoded, in the order the request gives them.
///
/// Take it as a handler argument, which reads the query string without the body, so it may come
/// in any position:
///
/// ```no_run
/// use crenspire_querybuilder::QueryParams;
///
/// pub async fn index(params: QueryParams) -> String {
///     format!("{} parameters", params.pairs().len())
/// }
/// ```
///
/// You may also build it from a [`Request`] with `QueryParams::from(&request)`, or from text
/// with [`QueryParams::parse`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryParams {
    pairs: Vec<(String, String)>,
}

impl QueryParams {
    /// Decodes a query string such as `filter[status]=paid&sort=-total`, without its `?`. Pairs
    /// that don't decode are left out.
    #[must_use]
    pub fn parse(query: &str) -> Self {
        Self {
            pairs: serde_urlencoded::from_str(query.trim_start_matches('?')).unwrap_or_default(),
        }
    }

    /// Builds the parameters from key-value pairs, as for a test or a console command.
    #[must_use]
    pub fn from_pairs<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            pairs: pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }

    /// Returns the decoded key-value pairs.
    #[must_use]
    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    /// Returns the first value of `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

impl From<&Request> for QueryParams {
    fn from(request: &Request) -> Self {
        Self::parse(request.uri().query().unwrap_or_default())
    }
}

impl From<&str> for QueryParams {
    fn from(query: &str) -> Self {
        Self::parse(query)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for QueryParams {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self::parse(parts.uri.query().unwrap_or_default()))
    }
}

/// One `filter[name]` or `filter[name][operator]` parameter.
#[derive(Debug, Clone, Default)]
pub(crate) struct FilterInput {
    pub(crate) operator: Option<String>,
    pub(crate) values: Vec<String>,
}

/// What a request's query string asks of a query.
#[derive(Debug, Default)]
pub(crate) struct Input {
    /// Each filter the request names, in the order it first names them, with its parameters.
    pub(crate) filters: Vec<(String, Vec<FilterInput>)>,
    pub(crate) sorts: Vec<String>,
    pub(crate) includes: Vec<String>,
    /// Each fieldset by its resource: "" for `fields=..`, and the bracket for `fields[orders]=..`.
    pub(crate) fields: Vec<(String, Vec<String>)>,
}

impl Input {
    /// Reads what `params` ask for. A malformed parameter is an error unless `config` ignores
    /// that part's errors.
    pub(crate) fn parse(params: &QueryParams, config: &QueryBuilderConfig) -> Result<Self, InvalidQuery> {
        let mut input = Self::default();
        let delimiter = config.delimiter.as_str();

        for (key, value) in params.pairs() {
            let Some((base, segments)) = split_key(key) else {
                continue;
            };
            if base == config.filter_param {
                let (name, operator) = match segments.as_slice() {
                    [name] if !name.is_empty() => (name.clone(), None),
                    [name, operator] if !name.is_empty() => {
                        (name.clone(), Some(operator.clone()).filter(|op| !op.is_empty()))
                    }
                    _ if config.ignore_invalid_filters => continue,
                    _ => {
                        return Err(InvalidQuery::invalid(
                            Part::Filter,
                            format!(
                                "The filter parameter `{key}` isn't valid: name a filter as {0}[name] or {0}[name][operator].",
                                config.filter_param
                            ),
                        ));
                    }
                };
                let entry = match input.filters.iter_mut().position(|(existing, _)| *existing == name) {
                    Some(i) => &mut input.filters[i].1,
                    None => {
                        input.filters.push((name, Vec::new()));
                        let last = input.filters.len() - 1;
                        &mut input.filters[last].1
                    }
                };
                // A repeated filter[name][] or filter[name] adds to the same list.
                match entry.iter_mut().find(|existing| existing.operator == operator) {
                    Some(existing) => existing.values.push(value.clone()),
                    None => entry.push(FilterInput {
                        operator,
                        values: vec![value.clone()],
                    }),
                }
            } else if base == config.sort_param {
                if !segments.is_empty() {
                    if config.ignore_invalid_sorts {
                        continue;
                    }
                    return Err(InvalidQuery::invalid(
                        Part::Sort,
                        format!(
                            "The sort parameter `{key}` isn't valid: give sorts as {}=-created_at,name.",
                            config.sort_param
                        ),
                    ));
                }
                input.sorts.extend(split(value, delimiter));
            } else if base == config.include_param {
                if !segments.is_empty() {
                    if config.ignore_invalid_includes {
                        continue;
                    }
                    return Err(InvalidQuery::invalid(
                        Part::Include,
                        format!(
                            "The include parameter `{key}` isn't valid: give includes as {}=customer,items.",
                            config.include_param
                        ),
                    ));
                }
                for name in split(value, delimiter) {
                    if !input.includes.contains(&name) {
                        input.includes.push(name);
                    }
                }
            } else if base == config.fields_param {
                let resource = match segments.as_slice() {
                    [] => String::new(),
                    [resource] => resource.clone(),
                    _ if config.ignore_invalid_fields => continue,
                    _ => {
                        return Err(InvalidQuery::invalid(
                            Part::Fields,
                            format!(
                                "The fields parameter `{key}` isn't valid: give fields as {}[resource]=id,name.",
                                config.fields_param
                            ),
                        ));
                    }
                };
                let fields = split(value, delimiter);
                match input.fields.iter_mut().find(|(existing, _)| *existing == resource) {
                    Some((_, existing)) => existing.extend(fields),
                    None => input.fields.push((resource, fields)),
                }
            }
        }

        Ok(input)
    }
}

/// Splits a key such as `filter[total][gte]` into `filter` and the text inside each pair of
/// brackets, `total` and `gte`. Returns `None` for a key whose brackets don't pair up.
pub(crate) fn split_key(key: &str) -> Option<(&str, Vec<String>)> {
    let Some(start) = key.find('[') else {
        return Some((key, Vec::new()));
    };
    let (base, mut rest) = key.split_at(start);
    let mut segments = Vec::new();
    while !rest.is_empty() {
        let inner = rest.strip_prefix('[')?;
        let end = inner.find(']')?;
        segments.push(inner[..end].to_owned());
        rest = &inner[end + 1..];
    }

    Some((base, segments))
}

/// Splits `value` on `delimiter`, trims each item, and drops empty ones.
pub(crate) fn split(value: &str, delimiter: &str) -> Vec<String> {
    value
        .split(delimiter)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_split_into_their_brackets() {
        assert_eq!(
            split_key("filter[total][gte]"),
            Some(("filter", vec!["total".to_owned(), "gte".to_owned()]))
        );
        assert_eq!(split_key("sort"), Some(("sort", Vec::new())));
        assert_eq!(split_key("filter[total"), None);
    }

    #[test]
    fn the_query_string_is_read_into_parts() {
        let params = QueryParams::parse(
            "filter[status]=paid,shipped&filter[total][gte]=10&sort=-total,name&include=customer&fields[orders]=id,total",
        );
        let input = Input::parse(&params, &QueryBuilderConfig::default()).expect("valid");

        assert_eq!(input.filters.len(), 2);
        assert_eq!(input.filters[1].1[0].operator.as_deref(), Some("gte"));
        assert_eq!(input.sorts, ["-total", "name"]);
        assert_eq!(input.includes, ["customer"]);
        assert_eq!(
            input.fields,
            [("orders".to_owned(), vec!["id".to_owned(), "total".to_owned()])]
        );
    }
}
