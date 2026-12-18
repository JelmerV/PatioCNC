//! Typed settings fields: what a value is ([`FieldKind`]), what a form asks ([`FieldSpec`]), the value itself ([`FieldValue`]) and
//! the check every value passes before a tool sees it ([`validate`]).
//!
//! One vocabulary for every form (model plan K5): the registered shape tools ([`crate::tools`]) describe their parameters with
//! it now; the operation cards' `opkind::Setting` rows describe theirs with the same kinds (`Setting::spec` and
//! `Setting::field_kind`), which their setters check (`opkind::edit::set`, Ext 7d) and their length rows draw with the shared
//! control.
//! A form is a `&'static [FieldSpec]`: the order is the order on screen, the keys are stable (tests and scripts name a field by
//! its key) and every label is a translation key. Lengths are millimetres, angles degrees, percentages % and durations seconds, whatever the display units are:
//! the GUI renderer (`gui/src/fields.rs`) converts at the field, as every other length field does.
//!
//! [`Values`] holds one value per field of a form, in the form's order. It is built from the defaults and changed only through
//! [`Values::set`], which validates, so a tool reading [`Values`] reads finite, in-range values of the right kind.
use crate::i18n::{tr, tr_f};
use crate::model::Tool;

/// One option of a [`FieldKind::Choice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The stable key a value holds (never translated, never changed once released).
    pub key: &'static str,
    /// What the form shows (a translation key).
    pub label: &'static str,
    /// What hovering the option says (a translation key).
    pub tip: Option<&'static str>,
}

/// What kind of value a field holds, with its limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldKind {
    /// A length in mm, `min..=max`; `speed` is the drag step and `decimals` the places shown (in mm; the renderer adapts both to
    /// inches).
    Length {
        min: f64,
        max: f64,
        speed: f64,
        decimals: usize,
    },
    /// An angle in degrees, `min..=max`.
    Angle { min: f64, max: f64 },
    /// A whole number, `min..=max`.
    Count { min: i64, max: i64 },
    /// A percentage, `min..=max` (of the tool diameter, of the feed: the setting says of what).
    Percent { min: f64, max: f64 },
    /// A duration in seconds, `min..=max`.
    Seconds { min: f64, max: f64 },
    /// On or off.
    Bool,
    /// One of a fixed list, by key.
    Choice(&'static [Choice]),
    /// A cutter of the project's tool list, by its id; `None` is "no tool".
    Tool,
    /// Free text of at most `max_chars` characters.
    Text { max_chars: usize },
}

/// A field's value. Its variant always matches the field's [`FieldKind`] (see [`validate`]).
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// mm
    Length(f64),
    /// degrees
    Angle(f64),
    Count(i64),
    /// %
    Percent(f64),
    /// seconds
    Seconds(f64),
    Bool(bool),
    /// The key of a [`Choice`].
    Choice(&'static str),
    /// The id of a project tool, or none.
    Tool(Option<String>),
    Text(String),
}

/// One field of a form.
#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    /// Stable key, unique within its form.
    pub key: &'static str,
    /// The label (a translation key).
    pub label: &'static str,
    /// What hovering the field says (a translation key).
    pub tip: Option<&'static str>,
    pub kind: FieldKind,
    /// The value a new form starts with. Must pass [`validate`] (checked by [`check_form`]).
    pub default: DefaultValue,
    /// When the field applies: an inactive field keeps its value but is not shown, and the tool ignores it.
    pub when: When,
}

/// When a field applies, by the value of an earlier field of the same form (checked by [`check_form`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    /// While choice field `key` holds one of `any`.
    Choice {
        key: &'static str,
        any: &'static [&'static str],
    },
    /// While on/off field `key` is `is`.
    Flag {
        key: &'static str,
        is: bool,
    },
    /// Always applies, but the form renderer leaves it out: the tool's own controls under the form set it (Fit joints'
    /// per-feature overrides, a list as long as the design has features).
    Own,
}

/// A default that can live in a `const` (a [`FieldValue`] holds a `String` for text and tools).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultValue {
    Length(f64),
    Angle(f64),
    Count(i64),
    Percent(f64),
    Seconds(f64),
    Bool(bool),
    Choice(&'static str),
    /// No tool chosen.
    NoTool,
    Text(&'static str),
}

impl DefaultValue {
    pub fn value(self) -> FieldValue {
        match self {
            DefaultValue::Length(v) => FieldValue::Length(v),
            DefaultValue::Angle(v) => FieldValue::Angle(v),
            DefaultValue::Count(v) => FieldValue::Count(v),
            DefaultValue::Percent(v) => FieldValue::Percent(v),
            DefaultValue::Seconds(v) => FieldValue::Seconds(v),
            DefaultValue::Bool(v) => FieldValue::Bool(v),
            DefaultValue::Choice(k) => FieldValue::Choice(k),
            DefaultValue::NoTool => FieldValue::Tool(None),
            DefaultValue::Text(s) => FieldValue::Text(s.to_string()),
        }
    }
}

/// What a validation needs to know besides the field: the cutters a [`FieldKind::Tool`] may name.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldContext<'a> {
    pub tools: &'a [Tool],
}

/// Why a value was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldError {
    /// The form has no field with this key.
    UnknownField(String),
    /// The value is of another kind than the field (a text for a length...).
    WrongKind { field: &'static str },
    /// Not a number (NaN or infinite).
    NotFinite { field: &'static str },
    /// Outside the field's limits.
    OutOfRange {
        field: &'static str,
        min: f64,
        max: f64,
    },
    /// Not one of the field's choices.
    UnknownChoice { field: &'static str, key: String },
    /// No tool of the project has this id.
    UnknownTool { field: &'static str, id: String },
    /// Longer than the field allows.
    TooLong { field: &'static str, max: usize },
}

impl FieldError {
    /// The message for the user, translated.
    pub fn message(&self) -> String {
        match self {
            FieldError::UnknownField(k) => tr_f("There is no setting “{key}”.", &[("key", k)]),
            FieldError::WrongKind { field } => tr_f(
                "“{field}” cannot take that kind of value.",
                &[("field", &tr(field))],
            ),
            FieldError::NotFinite { field } => {
                tr_f("“{field}” needs a number.", &[("field", &tr(field))])
            }
            FieldError::OutOfRange { field, min, max } => tr_f(
                "“{field}” must be between {min} and {max}.",
                &[("field", &tr(field)), ("min", min), ("max", max)],
            ),
            FieldError::UnknownChoice { field, key } => tr_f(
                "“{field}” has no option “{key}”.",
                &[("field", &tr(field)), ("key", key)],
            ),
            FieldError::UnknownTool { field, id } => tr_f(
                "“{field}”: the project has no tool “{id}”.",
                &[("field", &tr(field)), ("id", id)],
            ),
            FieldError::TooLong { field, max } => tr_f(
                "“{field}” takes at most {max} characters.",
                &[("field", &tr(field)), ("max", max)],
            ),
        }
    }
}

impl std::fmt::Display for FieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for FieldError {}

/// Checks `v` against field `spec`: the kind matches, numbers are finite and within the limits, a choice is one of the options,
/// a tool is one of `ctx.tools` and a text is short enough. Returns the value to store (unchanged: nothing is clamped, so a
/// value never silently becomes another one).
pub fn validate(
    spec: &FieldSpec,
    v: FieldValue,
    ctx: &FieldContext,
) -> Result<FieldValue, FieldError> {
    check_value(spec.kind, spec.label, v, ctx)
}

/// [`validate`] for a field known only by its kind and label (`field`, named in the error): what an operation setting's setter
/// checks (`opkind::edit::set`), whose field has no constant default to make a [`FieldSpec`] of.
pub fn check_value(
    kind: FieldKind,
    field: &'static str,
    v: FieldValue,
    ctx: &FieldContext,
) -> Result<FieldValue, FieldError> {
    let range = |x: f64, min: f64, max: f64| {
        if !x.is_finite() {
            Err(FieldError::NotFinite { field })
        } else if x < min || x > max {
            Err(FieldError::OutOfRange { field, min, max })
        } else {
            Ok(())
        }
    };
    match (kind, &v) {
        (FieldKind::Length { min, max, .. }, FieldValue::Length(x))
        | (FieldKind::Angle { min, max }, FieldValue::Angle(x))
        | (FieldKind::Percent { min, max }, FieldValue::Percent(x))
        | (FieldKind::Seconds { min, max }, FieldValue::Seconds(x)) => range(*x, min, max)?,
        (FieldKind::Count { min, max }, FieldValue::Count(x)) => {
            if *x < min || *x > max {
                return Err(FieldError::OutOfRange {
                    field,
                    min: min as f64,
                    max: max as f64,
                });
            }
        }
        (FieldKind::Bool, FieldValue::Bool(_)) => {}
        (FieldKind::Choice(opts), FieldValue::Choice(k)) => {
            if !opts.iter().any(|o| o.key == *k) {
                return Err(FieldError::UnknownChoice {
                    field,
                    key: k.to_string(),
                });
            }
        }
        (FieldKind::Tool, FieldValue::Tool(id)) => {
            if let Some(id) = id {
                if !ctx.tools.iter().any(|t| &t.id == id) {
                    return Err(FieldError::UnknownTool {
                        field,
                        id: id.clone(),
                    });
                }
            }
        }
        (FieldKind::Text { max_chars }, FieldValue::Text(s)) => {
            if s.chars().count() > max_chars {
                return Err(FieldError::TooLong {
                    field,
                    max: max_chars,
                });
            }
        }
        _ => return Err(FieldError::WrongKind { field }),
    }
    Ok(v)
}

/// Why a form's declaration is wrong (a programming error the registry tests catch).
#[derive(Clone, Debug, PartialEq)]
pub enum FormError {
    /// Two fields share a key.
    DuplicateKey(&'static str),
    /// A key is empty or not lower-case ASCII letters, digits and `_`.
    BadKey(&'static str),
    /// A field's limits are empty or not finite, or a choice has no options or repeats a key.
    BadLimits(&'static str),
    /// A field's default does not pass its own validation.
    BadDefault(&'static str, FieldError),
    /// A field's [`When`] names no earlier field of the right kind, or a choice that field does not have.
    BadCondition(&'static str),
}

/// Checks a form's declaration: unique, well-formed keys, sound limits and valid defaults.
pub fn check_form(form: &[FieldSpec]) -> Result<(), FormError> {
    for (i, f) in form.iter().enumerate() {
        if f.key.is_empty()
            || !f
                .key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(FormError::BadKey(f.key));
        }
        if form[..i].iter().any(|g| g.key == f.key) {
            return Err(FormError::DuplicateKey(f.key));
        }
        let sound = match f.kind {
            FieldKind::Length {
                min, max, speed, ..
            } => min.is_finite() && max.is_finite() && min <= max && speed > 0.0,
            FieldKind::Angle { min, max }
            | FieldKind::Percent { min, max }
            | FieldKind::Seconds { min, max } => min.is_finite() && max.is_finite() && min <= max,
            FieldKind::Count { min, max } => min <= max,
            FieldKind::Choice(opts) => {
                !opts.is_empty()
                    && opts.iter().enumerate().all(|(j, o)| {
                        !o.key.is_empty() && !opts[..j].iter().any(|p| p.key == o.key)
                    })
            }
            FieldKind::Bool | FieldKind::Tool | FieldKind::Text { .. } => true,
        };
        if !sound {
            return Err(FormError::BadLimits(f.key));
        }
        validate(f, f.default.value(), &FieldContext::default())
            .map_err(|e| FormError::BadDefault(f.key, e))?;
        let earlier = |k: &str| form[..i].iter().find(|g| g.key == k);
        let sound = match f.when {
            When::Always | When::Own => true,
            When::Choice { key, any } => match earlier(key).map(|g| g.kind) {
                Some(FieldKind::Choice(opts)) => {
                    !any.is_empty() && any.iter().all(|a| opts.iter().any(|o| o.key == *a))
                }
                _ => false,
            },
            When::Flag { key, .. } => earlier(key).is_some_and(|g| g.kind == FieldKind::Bool),
        };
        if !sound {
            return Err(FormError::BadCondition(f.key));
        }
    }
    Ok(())
}

/// True when `a` and `b` are the same form: the same keys in the same order (a `const` form may sit at more than one address).
pub fn same_form(a: &[FieldSpec], b: &[FieldSpec]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.key == y.key)
}

/// One validated value per field of a form, in the form's order.
#[derive(Clone, Debug)]
pub struct Values {
    form: &'static [FieldSpec],
    vals: Vec<FieldValue>,
}

impl PartialEq for Values {
    /// Same form (the same declaration) and equal values.
    fn eq(&self, other: &Values) -> bool {
        same_form(self.form, other.form) && self.vals == other.vals
    }
}

impl Values {
    /// The form's defaults.
    pub fn defaults(form: &'static [FieldSpec]) -> Values {
        Values {
            form,
            vals: form.iter().map(|f| f.default.value()).collect(),
        }
    }

    pub fn form(&self) -> &'static [FieldSpec] {
        self.form
    }

    /// The value of field `key`.
    pub fn get(&self, key: &str) -> Option<&FieldValue> {
        self.form
            .iter()
            .position(|f| f.key == key)
            .map(|i| &self.vals[i])
    }

    /// The fields with their values, in the form's order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static FieldSpec, &FieldValue)> {
        self.form.iter().zip(&self.vals)
    }

    /// Sets field `key` to `v` when [`validate`] accepts it; otherwise nothing changes.
    pub fn set(&mut self, key: &str, v: FieldValue, ctx: &FieldContext) -> Result<(), FieldError> {
        let i = self
            .form
            .iter()
            .position(|f| f.key == key)
            .ok_or_else(|| FieldError::UnknownField(key.to_string()))?;
        self.vals[i] = validate(&self.form[i], v, ctx)?;
        Ok(())
    }

    /// The values as a generated set saves them (`model::SavedSettings`, Ext 5g): every field, by key.
    pub fn saved(&self) -> crate::model::SavedSettings {
        use crate::model::SavedValue as S;
        self.iter()
            .map(|(f, v)| {
                let s = match v {
                    FieldValue::Length(x)
                    | FieldValue::Angle(x)
                    | FieldValue::Percent(x)
                    | FieldValue::Seconds(x) => S::Number(*x),
                    FieldValue::Count(n) => S::Number(*n as f64),
                    FieldValue::Bool(b) => S::Bool(*b),
                    FieldValue::Choice(k) => S::Text((*k).to_string()),
                    FieldValue::Tool(Some(t)) | FieldValue::Text(t) => S::Text(t.clone()),
                    FieldValue::Tool(None) => S::None,
                };
                (f.key.to_string(), s)
            })
            .collect()
    }

    /// The values of `form` from saved settings: each field takes its saved value when [`validate`] accepts it with `ctx`,
    /// and its default otherwise (a field the record does not have, a value out of range, a cutter that is gone).
    pub fn from_saved(
        form: &'static [FieldSpec],
        saved: &crate::model::SavedSettings,
        ctx: &FieldContext,
    ) -> Values {
        use crate::model::SavedValue as S;
        let mut v = Values::defaults(form);
        for f in form {
            let Some(s) = saved.get(f.key) else { continue };
            let value = match (f.kind, s) {
                (FieldKind::Length { .. }, S::Number(x)) => Some(FieldValue::Length(*x)),
                (FieldKind::Angle { .. }, S::Number(x)) => Some(FieldValue::Angle(*x)),
                (FieldKind::Percent { .. }, S::Number(x)) => Some(FieldValue::Percent(*x)),
                (FieldKind::Seconds { .. }, S::Number(x)) => Some(FieldValue::Seconds(*x)),
                (FieldKind::Count { .. }, S::Number(x)) if x.fract() == 0.0 => {
                    Some(FieldValue::Count(*x as i64))
                }
                (FieldKind::Bool, S::Bool(b)) => Some(FieldValue::Bool(*b)),
                (FieldKind::Choice(cs), S::Text(k)) => cs
                    .iter()
                    .find(|c| c.key == k.as_str())
                    .map(|c| FieldValue::Choice(c.key)),
                (FieldKind::Tool, S::Text(t)) => Some(FieldValue::Tool(Some(t.clone()))),
                (FieldKind::Tool, S::None) => Some(FieldValue::Tool(None)),
                (FieldKind::Text { .. }, S::Text(t)) => Some(FieldValue::Text(t.clone())),
                _ => None,
            };
            if let Some(value) = value {
                // refused: the field keeps its default
                let _ = v.set(f.key, value, ctx);
            }
        }
        v
    }

    /// Checks the values of the fields that apply ([`Values::shown`]) again with `ctx`: a value was valid when it was set, but
    /// the project's tool list may have changed since (another project, a deleted cutter). The first refusal, in form order.
    /// A field that does not apply is not checked: the tool ignores it.
    pub fn check(&self, ctx: &FieldContext) -> Result<(), FieldError> {
        for (f, v) in self.iter() {
            if self.shown(f.key) {
                validate(f, v.clone(), ctx)?;
            }
        }
        Ok(())
    }

    /// [`Values::check`] by the fields of `form` in place of the values' own: their limits, choices and conditions. For values
    /// that came with a form of the same keys ([`same_form`]) that another declaration may have given other limits; a form
    /// of other keys is refused.
    pub fn check_as(
        &self,
        form: &'static [FieldSpec],
        ctx: &FieldContext,
    ) -> Result<(), FieldError> {
        if let Some(f) = self.form.iter().zip(form).find(|(a, b)| a.key != b.key) {
            return Err(FieldError::UnknownField(f.0.key.to_string()));
        }
        if self.form.len() != form.len() {
            let n = self.form.len().min(form.len());
            let extra = self.form.get(n).or(form.get(n));
            return Err(FieldError::UnknownField(
                extra.map_or_else(String::new, |f| f.key.to_string()),
            ));
        }
        Values {
            form,
            vals: self.vals.clone(),
        }
        .check(ctx)
    }

    /// Puts each value `ctx` now refuses back to its field's default (a cutter the project no longer has becomes "no tool").
    /// True when a value changed.
    pub fn refresh(&mut self, ctx: &FieldContext) -> bool {
        let mut changed = false;
        for (f, v) in self.form.iter().zip(self.vals.iter_mut()) {
            if validate(f, v.clone(), ctx).is_err() {
                *v = f.default.value();
                changed = true;
            }
        }
        changed
    }

    /// True when field `key` applies with the current values: its [`When`] holds and the field it depends on applies too (a
    /// field under a hidden field is hidden, whatever that field's value). False for a key the form lacks.
    pub fn shown(&self, key: &str) -> bool {
        let Some(f) = self.form.iter().find(|f| f.key == key) else {
            return false;
        };
        // a condition names an earlier field (`check_form`), so this ends
        match f.when {
            When::Always | When::Own => true,
            When::Choice { key, any } => {
                self.choice(key).is_some_and(|k| any.contains(&k)) && self.shown(key)
            }
            When::Flag { key, is } => self.flag(key) == Some(is) && self.shown(key),
        }
    }

    /// The length (mm) of field `key`; `None` when the form has no such length field.
    pub fn length(&self, key: &str) -> Option<f64> {
        match self.get(key) {
            Some(FieldValue::Length(v)) => Some(*v),
            _ => None,
        }
    }

    /// The on/off value of field `key`.
    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(FieldValue::Bool(v)) => Some(*v),
            _ => None,
        }
    }

    /// The choice key of field `key`.
    pub fn choice(&self, key: &str) -> Option<&'static str> {
        match self.get(key) {
            Some(FieldValue::Choice(k)) => Some(k),
            _ => None,
        }
    }

    /// A stable hash of the values, for preview caches: equal values hash equal (lengths and angles by their bits).
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (f, v) in self.iter() {
            f.key.hash(&mut h);
            match v {
                FieldValue::Length(x)
                | FieldValue::Angle(x)
                | FieldValue::Percent(x)
                | FieldValue::Seconds(x) => x.to_bits().hash(&mut h),
                FieldValue::Count(x) => x.hash(&mut h),
                FieldValue::Bool(x) => x.hash(&mut h),
                FieldValue::Choice(k) => k.hash(&mut h),
                FieldValue::Tool(t) => t.hash(&mut h),
                FieldValue::Text(s) => s.hash(&mut h),
            }
        }
        h.finish()
    }
}

#[cfg(test)]
mod tests;
