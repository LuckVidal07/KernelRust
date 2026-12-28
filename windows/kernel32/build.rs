//! Funções que a `kernel32` só encaminha à `ntdll`. Precisa ser um encaminhamento, e não
//! uma função que chama a outra: várias examinam a pilha de quem as chamou.

fn main() {
    let same = [
        "RtlAddFunctionTable",
        "RtlDeleteFunctionTable",
        "RtlCaptureContext",
        "RtlLookupFunctionEntry",
        "RtlPcToFileHeader",
        "RtlRaiseException",
        "RtlRestoreContext",
        "RtlUnwind",
        "RtlUnwindEx",
        "RtlVirtualUnwind",
        "__C_specific_handler",
    ];
    for f in same {
        println!("cargo::rustc-link-arg-cdylib=/EXPORT:{f}=ntdll.{f}");
    }
    for f in ["AddVectored", "RemoveVectored"] {
        for kind in ["ExceptionHandler", "ContinueHandler"] {
            println!("cargo::rustc-link-arg-cdylib=/EXPORT:{f}{kind}=ntdll.Rtl{f}{kind}");
        }
    }
    println!("cargo::rustc-link-arg-cdylib=/NOENTRY");
    println!("cargo::rerun-if-changed=build.rs");
}
