use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};
pub fn settings() -> [(&'static str, &'static str); 26] {
    [
        ("Звук", "ms-settings:sound"),
        ("Дисплей и масштаб", "ms-settings:display"),
        ("Bluetooth и устройства", "ms-settings:bluetooth"),
        ("Сеть и Интернет", "ms-settings:network-status"),
        ("Wi-Fi", "ms-settings:network-wifi"),
        ("Уведомления", "ms-settings:notifications"),
        ("Микшер громкости", "ms-settings:apps-volume"),
        ("Дата и время", "ms-settings:dateandtime"),
        ("Язык и регион", "ms-settings:regionlanguage"),
        ("Питание и батарея", "ms-settings:powersleep"),
        ("Персонализация", "ms-settings:personalization"),
        ("Память и диски", "ms-settings:storagesense"),
        ("Приложения и компоненты", "ms-settings:appsfeatures"),
        ("Центр обновления Windows", "ms-settings:windowsupdate"),
        ("Мышь", "ms-settings:mousetouchpad"),
        ("Автозагрузка приложений", "ms-settings:startupapps"),
        ("Панель задач", "ms-settings:taskbar"),
        (
            "Фон рабочего стола",
            "ms-settings:personalization-background",
        ),
        ("Камера", "ms-settings:privacy-webcam"),
        ("Микрофон", "ms-settings:privacy-microphone"),
        ("Цвета Windows", "ms-settings:colors"),
        ("Ночной свет", "ms-settings:nightlight"),
        ("Подключённые устройства", "ms-settings:connecteddevices"),
        ("Буфер обмена", "ms-settings:clipboard"),
        ("Фокусировка", "ms-settings:quiethours"),
        ("Информация о системе", "ms-settings:about"),
    ]
}
fn uri(query: &str) -> String {
    use std::fmt::Write;
    let mut url = String::from("search-ms:query=");
    for byte in query.trim().bytes() {
        let _ = write!(url, "%{byte:02X}");
    }
    url
}
pub fn files(query: &str) {
    if query.trim().is_empty() {
        return;
    }
    let target = crate::layer::wide(&uri(query));
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}
#[test]
fn encoded_query() {
    assert_eq!(uri(" я& "), "search-ms:query=%D1%8F%26");
}
