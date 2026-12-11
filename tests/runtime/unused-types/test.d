import wit.foo.bar.test;

import wit.foo.bar.component.exports : UnusedEnum, UnusedRecord, UnusedVariant;

import wit.common;

@witInterface("foo:bar/component")
@witExport
void foo() {}

alias Exports = wit.foo.bar.test.Exports!(
    foo
);
