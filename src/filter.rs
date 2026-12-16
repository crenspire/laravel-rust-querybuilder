//! Filters: `filter[name]=value` and `filter[name][operator]=value`.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use laravel::db::{Builder, Condition, Expr, Value, all, any, col};
use laravel::model::{Model, Relation};

use crate::error::{InvalidQuery, Part};
use crate::params::{FilterInput, split};

/// A comparison a request may ask an [`AllowedFilter::operator`] filter for, as the second
/// bracket of `filter[total][gte]=100`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Operator {
    /// `eq`: equals the value, or one of a list. A filter without an operator compares this way.
    Eq,
    /// `ne`: differs from the value, or from every value of a list.
    Ne,
    /// `gt`: greater than the value.
    Gt,
    /// `gte`: greater than or equal to the value.
    Gte,
    /// `lt`: less than the value.
    Lt,
    /// `lte`: less than or equal to the value.
    Lte,
    /// `between`: between two values, inclusive, as in `filter[total][between]=10,20`.
    Between,
    /// An operator of your own, which a [`AllowedFilter::callback`] filter reads.
    Custom(String),
}

impl Operator {
    /// The built-in operators, which an operator filter allows unless told otherwise.
    pub const BUILT_IN: [Self; 7] = [
        Self::Eq,
        Self::Ne,
        Self::Gt,
        Self::Gte,
        Self::Lt,
        Self::Lte,
        Self::Between,
    ];

    /// Returns the name a query string gives the operator.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Between => "between",
            Self::Custom(name) => name,
        }
    }

    fn read(name: &str) -> Self {
        match name {
            "eq" => Self::Eq,
            "ne" => Self::Ne,
            "gt" => Self::Gt,
            "gte" => Self::Gte,
            "lt" => Self::Lt,
            "lte" => Self::Lte,
            "between" => Self::Between,
            other => Self::Custom(other.to_owned()),
        }
    }
}

impl fmt::Display for Operator {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl From<&str> for Operator {
    fn from(name: &str) -> Self {
        Self::read(name)
    }
}

/// What a request gives a [`AllowedFilter::callback`] filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterValue {
    name: String,
    operator: Option<Operator>,
    raw: String,
    items: Vec<String>,
}

impl FilterValue {
    /// Returns the filter's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the operator of `filter[name][operator]`, or `None` when the request gives none.
    #[must_use]
    pub fn operator(&self) -> Option<&Operator> {
        self.operator.as_ref()
    }

    /// Returns the value as the request gives it, joined with the delimiter when it is given more
    /// than once.
    #[must_use]
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// Returns the value split on the delimiter, trimmed, without empty and ignored items.
    #[must_use]
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// Returns the first item.
    #[must_use]
    pub fn first(&self) -> &str {
        self.items.first().map_or("", String::as_str)
    }

    /// Reads the first item as a `T`, or returns an error that responds with a `400`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] when the item doesn't parse.
    pub fn parse<T: FromStr>(&self) -> Result<T, InvalidQuery> {
        self.first()
            .parse()
            .map_err(|_| self.invalid(format!("it can't be read as {}", short_type::<T>())))
    }

    /// Reads the first item as a boolean: `true`, `1`, `yes`, and `on`, or `false`, `0`, `no`,
    /// and `off`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidQuery`] for any other text.
    pub fn boolean(&self) -> Result<bool, InvalidQuery> {
        truthy(self.first()).ok_or_else(|| self.invalid("it isn't true or false"))
    }

    /// Returns the error for this value, with a reason such as "it isn't a whole number".
    #[must_use]
    pub fn invalid(&self, reason: impl fmt::Display) -> InvalidQuery {
        invalid_value(&self.name, &self.raw, reason)
    }
}

fn invalid_value(name: &str, value: &str, reason: impl fmt::Display) -> InvalidQuery {
    InvalidQuery::invalid(
        Part::Filter,
        format!("The filter `{name}` has an invalid value `{value}`: {reason}."),
    )
}

fn short_type<T>() -> &'static str {
    let name = std::any::type_name::<T>();
    name.rsplit("::").next().unwrap_or(name)
}

/// Reads a boolean the way a query string writes one.
pub(crate) fn truthy(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

type Parser = Arc<dyn Fn(&str) -> Result<Value<'static>, String> + Send + Sync>;
type ScopeFn<M> = Arc<dyn Fn(Builder<M>) -> Builder<M> + Send + Sync>;
type CallbackFn<M> = Arc<dyn Fn(Builder<M>, &FilterValue) -> Result<Builder<M>, InvalidQuery> + Send + Sync>;

enum Kind<M> {
    Exact,
    Partial,
    BeginsWith,
    EndsWith,
    Operator,
    Scope(ScopeFn<M>),
    Callback(CallbackFn<M>),
}

impl<M> Clone for Kind<M> {
    fn clone(&self) -> Self {
        match self {
            Self::Exact => Self::Exact,
            Self::Partial => Self::Partial,
            Self::BeginsWith => Self::BeginsWith,
            Self::EndsWith => Self::EndsWith,
            Self::Operator => Self::Operator,
            Self::Scope(scope) => Self::Scope(Arc::clone(scope)),
            Self::Callback(callback) => Self::Callback(Arc::clone(callback)),
        }
    }
}

/// A relationship that a filter's column belongs to.
#[derive(Clone)]
struct Through {
    table: &'static str,
    columns: Vec<&'static str>,
    exists: Arc<dyn Fn(Condition) -> Condition + Send + Sync>,
}

/// A filter a query allows. Build one with [`exact`](Self::exact), [`partial`](Self::partial),
/// [`begins_with`](Self::begins_with), [`ends_with`](Self::ends_with),
/// [`operator`](Self::operator), [`scope`](Self::scope), [`condition`](Self::condition), or
/// [`callback`](Self::callback), then change it with its other methods:
///
/// ```no_run
/// use crenspire_querybuilder::AllowedFilter;
/// # use laravel::model::model;
/// # #[model] pub struct Order { pub id: i64, pub status: String, pub total: i64 }
///
/// let filters: [AllowedFilter<Order>; 2] = [
///     AllowedFilter::exact("status").default(["pending"]).ignore(["all"]),
///     AllowedFilter::operator("total").parse_as::<i64>(),
/// ];
/// ```
pub struct AllowedFilter<M> {
    pub(crate) name: String,
    column: Option<String>,
    kind: Kind<M>,
    through: Option<Through>,
    pub(crate) defaults: Option<Vec<String>>,
    nullable: bool,
    ignored: Vec<String>,
    operators: Vec<Operator>,
    parser: Option<Parser>,
    whole: bool,
}

impl<M> Clone for AllowedFilter<M> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            column: self.column.clone(),
            kind: self.kind.clone(),
            through: self.through.clone(),
            defaults: self.defaults.clone(),
            nullable: self.nullable,
            ignored: self.ignored.clone(),
            operators: self.operators.clone(),
            parser: self.parser.clone(),
            whole: self.whole,
        }
    }
}

impl<M> fmt::Debug for AllowedFilter<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AllowedFilter")
            .field("name", &self.name)
            .field("column", &self.column)
            .field("through", &self.through.as_ref().map(|through| through.table))
            .finish_non_exhaustive()
    }
}

impl<M: Model> AllowedFilter<M> {
    fn new(name: impl Into<String>, kind: Kind<M>) -> Self {
        Self {
            name: name.into(),
            column: None,
            kind,
            through: None,
            defaults: None,
            nullable: false,
            ignored: Vec::new(),
            operators: Vec::new(),
            parser: None,
            whole: false,
        }
    }

    /// Allows `filter[name]=value`, keeping rows whose column equals the value. A list such as
    /// `filter[status]=paid,shipped` keeps rows that equal any of them. The values `true` and
    /// `false` compare as booleans and other values as text, unless you call
    /// [`parse_as`](Self::parse_as) or [`parse_with`](Self::parse_with).
    #[must_use]
    pub fn exact(name: impl Into<String>) -> Self {
        Self::new(name, Kind::Exact)
    }

    /// Allows `filter[name]=text`, keeping rows whose column contains the text, ignoring case.
    /// The text's `%` and `_` match only themselves. A list keeps rows that contain any of them.
    #[must_use]
    pub fn partial(name: impl Into<String>) -> Self {
        Self::new(name, Kind::Partial)
    }

    /// Allows `filter[name]=text`, keeping rows whose column starts with the text.
    #[must_use]
    pub fn begins_with(name: impl Into<String>) -> Self {
        Self::new(name, Kind::BeginsWith)
    }

    /// Allows `filter[name]=text`, keeping rows whose column ends with the text.
    #[must_use]
    pub fn ends_with(name: impl Into<String>) -> Self {
        Self::new(name, Kind::EndsWith)
    }

    /// Allows `filter[name][op]=value` for each built-in [`Operator`], so a request may ask for
    /// ranges such as `filter[total][gte]=10&filter[total][lte]=100`. Without an operator, the
    /// filter compares with [`Operator::Eq`].
    #[must_use]
    pub fn operator(name: impl Into<String>) -> Self {
        let mut filter = Self::new(name, Kind::Operator);
        filter.operators = Operator::BUILT_IN.to_vec();
        filter
    }

    /// Allows `filter[name]=true`, applying a scope that takes and returns the model's query
    /// when the value is true (or `1`, `yes`, `on`), and nothing when it is false. Any other value
    /// responds with a `400`:
    ///
    /// ```no_run
    /// # use crenspire_querybuilder::AllowedFilter;
    /// # use laravel::db::Builder;
    /// # use laravel::model::model;
    /// # #[model] pub struct Order { pub id: i64, pub total: i64 }
    /// impl Order {
    ///     pub fn large(query: Builder<Order>) -> Builder<Order> {
    ///         query.filter(Order::total.ge(1000))
    ///     }
    /// }
    ///
    /// let filter = AllowedFilter::scope("large", Order::large);
    /// ```
    #[must_use]
    pub fn scope(name: impl Into<String>, scope: impl Fn(Builder<M>) -> Builder<M> + Send + Sync + 'static) -> Self {
        Self::new(name, Kind::Scope(Arc::new(scope)))
    }

    /// Allows `filter[name]=true`, like [`scope`](Self::scope), for a scope that returns a
    /// condition, such as `Post::is_published`.
    #[must_use]
    pub fn condition(name: impl Into<String>, condition: impl Fn() -> Condition + Send + Sync + 'static) -> Self {
        Self::scope(name, move |query: Builder<M>| query.filter(condition()))
    }

    /// Allows `filter[name]=value` and filters with a function of your own, which receives the
    /// query and the request's [`FilterValue`]. Return [`FilterValue::invalid`] to respond with a
    /// `400`. The filter takes no operator unless you name some with
    /// [`operators`](Self::operators).
    #[must_use]
    pub fn callback(
        name: impl Into<String>,
        callback: impl Fn(Builder<M>, &FilterValue) -> Result<Builder<M>, InvalidQuery> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, Kind::Callback(Arc::new(callback)))
    }

    /// Filters `column` instead of the column named like the filter. It may be a path into a
    /// JSON column, such as `options->theme`.
    #[must_use]
    pub fn column(mut self, column: impl Into<String>) -> Self {
        self.column = Some(column.into());
        self
    }

    /// Filters a column of a relationship's model, keeping rows that have a related row that
    /// matches:
    ///
    /// ```no_run
    /// # use crenspire_querybuilder::AllowedFilter;
    /// # use laravel::model::{BelongsTo, model};
    /// # #[model] pub struct Customer { pub id: i64, pub email: String }
    /// # #[model] pub struct Order { pub id: i64, pub customer_id: i64, #[belongs_to] pub customer: BelongsTo<Customer> }
    /// let filter = AllowedFilter::exact("customer_email").through(Order::customer).column("email");
    /// ```
    #[must_use]
    pub fn through<R: Relation<M>>(mut self, relation: R) -> Self {
        let meta = &<R::Related as Model>::META;
        self.through = Some(Through {
            table: meta.table,
            columns: meta.columns.iter().map(|field| field.name).collect(),
            exists: Arc::new(move |condition| relation.exists_where(condition)),
        });
        self
    }

    /// Uses `values` when the request doesn't name the filter.
    #[must_use]
    pub fn default<S: Into<String>>(mut self, values: impl IntoIterator<Item = S>) -> Self {
        self.defaults = Some(values.into_iter().map(Into::into).collect());
        self
    }

    /// Lets the value `null` mean NULL: `filter[coupon]=null` keeps rows whose column is NULL,
    /// and `filter[coupon][ne]=null` keeps the others.
    #[must_use]
    pub fn nullable(mut self) -> Self {
        self.nullable = true;
        self
    }

    /// Skips the given values, so `filter[status]=all` from a select box filters nothing.
    #[must_use]
    pub fn ignore<S: Into<String>>(mut self, values: impl IntoIterator<Item = S>) -> Self {
        self.ignored.extend(values.into_iter().map(Into::into));
        self
    }

    /// Sets the operators the filter accepts. For an operator filter it narrows the built-in ones;
    /// for a callback filter it may name operators of your own.
    #[must_use]
    pub fn operators(mut self, operators: impl IntoIterator<Item = impl Into<Operator>>) -> Self {
        self.operators = operators.into_iter().map(Into::into).collect();
        self
    }

    /// Reads each value as a `T`, such as `i64` or `Timestamp`, before the query compares it, so
    /// the database receives a typed value. A value that doesn't parse responds with a `400`.
    #[must_use]
    pub fn parse_as<T>(self) -> Self
    where
        T: FromStr + Into<Value<'static>> + 'static,
    {
        self.parse_with(|text| {
            text.parse::<T>()
                .map(Into::into)
                .map_err(|_| format!("it can't be read as {}", short_type::<T>()))
        })
    }

    /// Reads each value with `parse`, whose error text completes "has an invalid value `x`: ".
    #[must_use]
    pub fn parse_with(
        mut self,
        parse: impl Fn(&str) -> Result<Value<'static>, String> + Send + Sync + 'static,
    ) -> Self {
        self.parser = Some(Arc::new(parse));
        self
    }

    /// Keeps the value whole instead of splitting it into a list on the delimiter.
    #[must_use]
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// Returns the name the request gives the filter.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Panics when the filter's column isn't a column of its model, naming the columns it has.
    #[track_caller]
    pub(crate) fn check(&self) {
        if matches!(self.kind, Kind::Scope(_) | Kind::Callback(_)) {
            return;
        }
        let column = self.column_name();
        let (owner, columns): (&str, Vec<&str>) = match &self.through {
            Some(through) => (through.table, through.columns.clone()),
            None => (M::META.table, M::META.columns.iter().map(|field| field.name).collect()),
        };
        let base = column.split("->").next().unwrap_or(column);
        if !columns.contains(&base) {
            panic!(
                "querybuilder: the filter `{}` reads `{column}`, but `{owner}` has no such column: its columns are {}",
                self.name,
                columns.join(", ")
            );
        }
    }

    fn column_name(&self) -> &str {
        self.column.as_deref().unwrap_or(&self.name)
    }

    /// The column, qualified with its table so it reads the same in joins and subqueries.
    fn expr(&self) -> Expr {
        let table = self.through.as_ref().map_or(M::META.table, |through| through.table);
        col(format!("{table}.{}", self.column_name()))
    }

    /// Wraps a condition on the column, for a filter through a relationship.
    fn on(&self, condition: Condition) -> Condition {
        match &self.through {
            Some(through) => (through.exists)(condition),
            None => condition,
        }
    }

    /// Parses `items`, taking `null` out when the filter is nullable.
    fn values(&self, items: &[String]) -> Result<(Vec<Value<'static>>, bool), InvalidQuery> {
        let mut values = Vec::new();
        let mut null = false;
        for item in items {
            if self.nullable && item.eq_ignore_ascii_case("null") {
                null = true;
                continue;
            }
            let value = match &self.parser {
                Some(parse) => parse(item).map_err(|reason| invalid_value(&self.name, item, reason))?,
                None => match item.to_ascii_lowercase().as_str() {
                    "true" => Value::Boolean(Some(true)),
                    "false" => Value::Boolean(Some(false)),
                    _ => Value::Text(Some(item.clone().into())),
                },
            };
            values.push(value);
        }

        Ok((values, null))
    }

    /// Adds what one parameter asks for to `query`.
    pub(crate) fn apply(
        &self,
        query: Builder<M>,
        input: &FilterInput,
        delimiter: &str,
    ) -> Result<Builder<M>, InvalidQuery> {
        let items: Vec<String> = if self.whole {
            input
                .values
                .iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
                .collect()
        } else {
            input.values.iter().flat_map(|value| split(value, delimiter)).collect()
        };
        let items: Vec<String> = items.into_iter().filter(|item| !self.ignored.contains(item)).collect();
        if items.is_empty() {
            return Ok(query);
        }

        let operator = input.operator.as_deref().map(Operator::read);
        if let Some(operator) = &operator
            && !self.operators.contains(operator)
        {
            let message = if self.operators.is_empty() {
                format!(
                    "The filter `{}` doesn't take an operator, but the request gives it `{operator}`.",
                    self.name
                )
            } else {
                let allowed: Vec<&str> = self.operators.iter().map(Operator::as_str).collect();
                format!(
                    "The filter `{}` doesn't take the operator `{operator}`. Allowed operator(s) are `{}`.",
                    self.name,
                    allowed.join(", ")
                )
            };
            return Err(InvalidQuery::invalid(Part::Filter, message));
        }

        match &self.kind {
            Kind::Exact => {
                let (values, null) = self.values(&items)?;
                Ok(query.filter(self.on(self.equals(values, null))))
            }
            Kind::Partial | Kind::BeginsWith | Kind::EndsWith => {
                let conditions = items.iter().map(|item| {
                    if self.nullable && item.eq_ignore_ascii_case("null") {
                        return self.expr().is_null();
                    }
                    match self.kind {
                        Kind::BeginsWith => self.expr().starts_with(item),
                        Kind::EndsWith => self.expr().ends_with(item),
                        _ => self.expr().contains(item),
                    }
                });
                Ok(query.filter(self.on(any(conditions))))
            }
            Kind::Operator => {
                let (values, null) = self.values(&items)?;
                let condition = self.compare(operator.unwrap_or(Operator::Eq), values, null, &items)?;
                Ok(query.filter(condition))
            }
            Kind::Scope(scope) => {
                let on = match items.as_slice() {
                    [item] => truthy(item),
                    _ => None,
                };
                match on {
                    Some(true) => Ok(scope(query)),
                    Some(false) => Ok(query),
                    None => Err(invalid_value(&self.name, &items.join(","), "it isn't true or false")),
                }
            }
            Kind::Callback(callback) => {
                let value = FilterValue {
                    name: self.name.clone(),
                    operator,
                    raw: input.values.join(delimiter),
                    items,
                };
                callback(query, &value)
            }
        }
    }

    /// The condition that the column equals one of `values`, or is NULL when `null` is true.
    fn equals(&self, values: Vec<Value<'static>>, null: bool) -> Condition {
        let mut conditions = Vec::new();
        if null {
            conditions.push(self.expr().is_null());
        }
        match values.len() {
            0 => {}
            1 => conditions.extend(values.into_iter().map(|value| self.expr().eq(value))),
            _ => conditions.push(self.expr().is_in(values)),
        }

        any(conditions)
    }

    fn compare(
        &self,
        operator: Operator,
        values: Vec<Value<'static>>,
        null: bool,
        items: &[String],
    ) -> Result<Condition, InvalidQuery> {
        let condition = match (operator, values.as_slice()) {
            (Operator::Eq, _) => self.equals(values, null),
            (Operator::Ne, _) => {
                let mut conditions = Vec::new();
                if null {
                    conditions.push(self.expr().is_not_null());
                }
                match values.len() {
                    0 => {}
                    1 => conditions.extend(values.into_iter().map(|value| self.expr().ne(value))),
                    _ => conditions.push(self.expr().is_not_in(values)),
                }
                all(conditions)
            }
            (Operator::Between, [low, high]) if !null => self.expr().between(low.clone(), high.clone()),
            (Operator::Between, _) => {
                return Err(InvalidQuery::invalid(
                    Part::Filter,
                    format!(
                        "The filter `{}` takes two values with `between`, such as 10,20, but the request gives `{}`.",
                        self.name,
                        items.join(",")
                    ),
                ));
            }
            (operator @ (Operator::Gt | Operator::Gte | Operator::Lt | Operator::Lte), [value]) if !null => {
                let value = value.clone();
                match operator {
                    Operator::Gt => self.expr().gt(value),
                    Operator::Gte => self.expr().ge(value),
                    Operator::Lt => self.expr().lt(value),
                    _ => self.expr().le(value),
                }
            }
            (operator, _) => {
                return Err(InvalidQuery::invalid(
                    Part::Filter,
                    format!(
                        "The filter `{}` compares with `{operator}` one value, but the request gives `{}`.",
                        self.name,
                        items.join(",")
                    ),
                ));
            }
        };

        Ok(condition)
    }
}
