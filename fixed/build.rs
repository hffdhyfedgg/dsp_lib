use std::env;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(fixed_arm_v7em_supported)");
    println!("cargo:rerun-if-env-changed=TARGET");

    // Разрешаем ARMv7E-M бэкенд исключительно для Cortex-M4/M7 с DSP-расширением.
    // Cortex-M3 (thumbv7m-*) и прочие архитектуры (ARMv6-M, Cortex-A/NEON) исключены.
    let target = env::var("TARGET").unwrap_or_default();
    if matches!(
        target.as_str(),
        "thumbv7em-none-eabi" | "thumbv7em-none-eabihf"
    ) {
        println!("cargo:rustc-cfg=fixed_arm_v7em_supported");
    }
}
