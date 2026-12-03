import wit.foo.bar.runner;

import wit.foo.bar.component.imports : UnusedEnum, UnusedRecord, UnusedVariant;

import wit.common;

@witInterface("$root")
@witExport
void run() {
    foo();
}

alias Exports = wit.foo.bar.runner.Exports!(
    run
);
