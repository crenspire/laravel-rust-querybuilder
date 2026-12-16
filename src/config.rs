//! The package's settings, read from `QUERYBUILDER_*` environment variables.

use laravel::config::Section;
use laravel::context::Context;

/// The package's configuration section.
///
/// Every field reads an environment variable, with the same names as the Go package. An
/// application may change the settings in code from `with_config`, which runs after the package's
/// provider, and a single query may change them with
/// [`QueryBuilder::configure`](crate::QueryBuilder::configure):
///
/// ```no_run
/// use crenspire_querybuilder::QueryBuilderConfig;
/// use laravel::Application;
///
/// Application::configure().with_config(|config, _| {
///     config.section_mut::<QueryBuilderConfig>().max_per_page = 50;
/// });
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Section)]
pub struct QueryBuilderConfig {
    /// The query parameter that holds filters, as in `filter[status]=paid`.
    #[env("QUERYBUILDER_FILTER_PARAM", default = "filter")]
    pub filter_param: String,

    /// The query parameter that holds sorts, as in `sort=-created_at,name`.
    #[env("QUERYBUILDER_SORT_PARAM", default = "sort")]
    pub sort_param: String,

    /// The query parameter that names relationships to load, as in `include=customer,items`.
    #[env("QUERYBUILDER_INCLUDE_PARAM", default = "include")]
    pub include_param: String,

    /// The query parameter that holds sparse fieldsets, as in `fields[orders]=id,total`.
    #[env("QUERYBUILDER_FIELDS_PARAM", default = "fields")]
    pub fields_param: String,

    /// The query parameter that holds the page number, or the cursor for cursor pagination.
    #[env("QUERYBUILDER_PAGE_PARAM", default = "page")]
    pub page_param: String,

    /// The query parameter that holds the page size.
    #[env("QUERYBUILDER_PER_PAGE_PARAM", default = "per_page")]
    pub per_page_param: String,

    /// The page size when the request doesn't give one.
    #[env("QUERYBUILDER_DEFAULT_PER_PAGE", default = 15)]
    pub default_per_page: u64,

    /// The largest page size a request may ask for. Larger sizes are lowered to it.
    #[env("QUERYBUILDER_MAX_PER_PAGE", default = 100)]
    pub max_per_page: u64,

    /// Separates the values of a list, as in `filter[status]=paid,shipped`.
    #[env("QUERYBUILDER_DELIMITER", default = ",")]
    pub delimiter: String,

    /// Skip filters that aren't allowed, or whose values are invalid, instead of failing with a
    /// `400`.
    #[env("QUERYBUILDER_IGNORE_INVALID_FILTERS", default = false)]
    pub ignore_invalid_filters: bool,

    /// Skip sorts that aren't allowed instead of failing with a `400`.
    #[env("QUERYBUILDER_IGNORE_INVALID_SORTS", default = false)]
    pub ignore_invalid_sorts: bool,

    /// Skip includes that aren't allowed instead of failing with a `400`.
    #[env("QUERYBUILDER_IGNORE_INVALID_INCLUDES", default = false)]
    pub ignore_invalid_includes: bool,

    /// Skip fields that aren't allowed instead of failing with a `400`.
    #[env("QUERYBUILDER_IGNORE_INVALID_FIELDS", default = false)]
    pub ignore_invalid_fields: bool,

    /// Use the default page size when `per_page` isn't a positive whole number, instead of failing
    /// with a `400`.
    #[env("QUERYBUILDER_IGNORE_INVALID_PAGINATION", default = false)]
    pub ignore_invalid_pagination: bool,
}

impl QueryBuilderConfig {
    /// Checks that the settings can work together, returning a message that names the variable
    /// to fix.
    ///
    /// # Errors
    ///
    /// Returns the problem when a parameter name is empty or two features share one, when the
    /// default page size is 0 or above the largest page size, or when the delimiter is empty.
    pub fn validate(&self) -> Result<(), String> {
        let params = [
            ("QUERYBUILDER_FILTER_PARAM", &self.filter_param),
            ("QUERYBUILDER_SORT_PARAM", &self.sort_param),
            ("QUERYBUILDER_INCLUDE_PARAM", &self.include_param),
            ("QUERYBUILDER_FIELDS_PARAM", &self.fields_param),
            ("QUERYBUILDER_PAGE_PARAM", &self.page_param),
            ("QUERYBUILDER_PER_PAGE_PARAM", &self.per_page_param),
        ];
        for (i, (variable, value)) in params.iter().enumerate() {
            if value.trim().is_empty() {
                return Err(format!("{variable} is empty: set it to a query parameter name"));
            }
            if let Some((other, _)) = params[..i].iter().find(|(_, earlier)| earlier == value) {
                return Err(format!(
                    "{other} and {variable} both read the query parameter `{value}`: give each its own name"
                ));
            }
        }
        if self.default_per_page == 0 {
            return Err("QUERYBUILDER_DEFAULT_PER_PAGE is 0: set it to at least 1".to_owned());
        }
        if self.max_per_page < self.default_per_page {
            return Err(format!(
                "QUERYBUILDER_MAX_PER_PAGE ({}) is below QUERYBUILDER_DEFAULT_PER_PAGE ({})",
                self.max_per_page, self.default_per_page
            ));
        }
        if self.delimiter.is_empty() {
            return Err("QUERYBUILDER_DELIMITER is empty: set it to a separator such as `,`".to_owned());
        }

        Ok(())
    }

    /// Returns the running application's settings, or the defaults when there is no application
    /// or it didn't register the provider.
    pub(crate) fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }
}
