use heck::{ToLowerCamelCase, ToUpperCamelCase};

const KEYWORDS: &[&str] = &[
    "break",
    "continue",
    "while",
    "try",
    "catch",
    "finally",
    "throw",
    "unless",
    "repeat",
    "mut",
    "nomatch",
    "noncomputable",
    "decreasing_by",
    "abbrev",
    "at",
    "attribute",
    "axiom",
    "by",
    "calc",
    "class",
    "def",
    "deriving",
    "do",
    "else",
    "end",
    "example",
    "export",
    "extends",
    "fun",
    "have",
    "hiding",
    "if",
    "import",
    "in",
    "inductive",
    "infix",
    "infixl",
    "infixr",
    "instance",
    "let",
    "local",
    "macro",
    "match",
    "mutual",
    "namespace",
    "notation",
    "open",
    "opaque",
    "partial",
    "postfix",
    "prefix",
    "private",
    "protected",
    "renaming",
    "return",
    "section",
    "set_option",
    "show",
    "structure",
    "syntax",
    "termination_by",
    "then",
    "theorem",
    "universe",
    "unsafe",
    "using",
    "variable",
    "where",
    "with",
    "from",
    "for",
    "mod",
    "nonrec",
    "initialize",
    "Type",
    "Sort",
    "Prop",
];

/// Names Lean generates for every structure or inductive type, which a field
/// or constructor must not reuse.
const RESERVED_MEMBERS: &[&str] = &[
    "mk",
    "rec",
    "recOn",
    "casesOn",
    "noConfusion",
    "noConfusionType",
    "below",
    "brecOn",
    "ibelow",
    "binductionOn",
    "ctorIdx",
    "toCtorIdx",
];

/// Core types that a generated type must not shadow when referenced by its
/// short name.
const BUILTIN_TYPES: &[&str] = &[
    "Array",
    "BaseIO",
    "Bool",
    "ByteArray",
    "Char",
    "Except",
    "Float",
    "Float32",
    "IO",
    "Int",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "List",
    "Nat",
    "Option",
    "Prod",
    "String",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "Unit",
];

/// A Lean identifier component, quoted with `«»` if it is a keyword.
pub fn ident(name: &str) -> String {
    if KEYWORDS.contains(&name) {
        format!("«{name}»")
    } else {
        name.to_string()
    }
}

/// `lowerCamelCase` identifier for a function, parameter, field or constructor.
pub fn member(name: &str) -> String {
    let mut s = name.to_lower_camel_case();
    if RESERVED_MEMBERS.contains(&s.as_str()) {
        s.push('_');
    }
    ident(&s)
}

/// `UpperCamelCase` identifier for a type.
pub fn type_name(name: &str) -> String {
    let mut s = name.to_upper_camel_case();
    if BUILTIN_TYPES.contains(&s.as_str()) {
        s.push('_');
    }
    ident(&s)
}

/// `UpperCamelCase` component of a namespace.
pub fn namespace(name: &str) -> String {
    ident(&name.to_upper_camel_case())
}

/// Escapes text for use inside a Lean `/-- ... -/` doc comment.
pub fn doc(contents: &str) -> String {
    contents.replace("-/", "- /")
}
