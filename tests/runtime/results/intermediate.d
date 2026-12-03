import wit.test.results.intermediate;
import imports = wit.test.results.test.imports;
import exports = wit.test.results.test.exports;

import wit.common;

exports.E toExportsE(imports.E e) {
    final switch (e) {
        case imports.E.a: return exports.E.a;
        case imports.E.b: return exports.E.b;
        case imports.E.c: return exports.E.c;
    }
}

@witInterface("test:results/test") {
    @witExport
    Result!(float, WitString) stringError(float a) {
        return imports.stringError(a);
    }
    
    @witExport
    Result!(float, exports.E) enumError(float a) {
        auto result = imports.enumError(a);
        if (result.isErr) {
            return result.unwrapErr().toExportsE.err!float;
        }
        return result.unwrap().ok!(exports.E);
    }

    @witExport
    Result!(float, exports.E2) recordError(float a) {
        auto result = imports.recordError(a);
        if (result.isErr) {
            auto err = result.unwrapErr();
            return exports.E2(line: err.line, column: err.column).err!float;
        }
        return result.unwrap().ok!(exports.E2);
    }
    
    @witExport
    Result!(float, exports.E3) variantError(float a) {
        auto result = imports.variantError(a);
        if (result.isErr) {
            auto err = result.unwrapErr();
            final switch (err.tag) {
                case imports.E3.Tag.e1:
                    return exports.E3.e1(err.getE1().toExportsE).err!float;
                case imports.E3.Tag.e2:
                    auto e2 = err.getE2();
                    return exports.E3.e2(exports.E2(line: e2.line, column: e2.column)).err!float;
            }
        }
        return result.unwrap().ok!(exports.E3);
    }
    
    @witExport
    Result!(uint, void) emptyError(uint a) {
        return imports.emptyError(a);
    }
    
    @witExport
    Result!(Result!(void, WitString), WitString) doubleError(uint a) {
        return imports.doubleError(a);
    }
}

alias Exports = wit.test.results.intermediate.Exports!(
    stringError,
    enumError,
    recordError,
    variantError,
    emptyError,
    doubleError
);
