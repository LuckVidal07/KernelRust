fn main() {
    println!("cargo:rustc-link-arg-cdylib=/NOENTRY");
    // Muitos jogos pedem estas funções pelo número, e não pelo nome.
    let numbers = [
        ("XInputGetState", "2"),
        ("XInputSetState", "3"),
        ("XInputGetCapabilities", "4"),
        ("XInputEnable", "5"),
        ("XInputGetDSoundAudioDeviceGuids", "6"),
        ("XInputGetBatteryInformation", "7"),
        ("XInputGetKeystroke", "8"),
        ("XInputGetAudioDeviceIds", "10"),
        ("XInputGetStateEx", "100"),
    ];
    for (name, number) in numbers {
        println!("cargo:rustc-link-arg-cdylib=/EXPORT:{name},@{number}");
    }
}
