// Shared by the ESP32 projects: the board's own light, and its BOOT button.
// DevKits for the S3, C3, C6 and C5 have a colour LED; the original ESP32 DevKitC has none,
// so there an LED on GPIO 2 (through 220 ohm to GND) is used.
#pragma once
#if defined(RGB_BUILTIN)
inline void light(uint8_t r, uint8_t g, uint8_t b) { rgbLedWrite(RGB_BUILTIN, r / 4, g / 4, b / 4); }
inline void lightBegin() {}
#else
const int LIGHT_PIN = 2;
inline void lightBegin() { pinMode(LIGHT_PIN, OUTPUT); }
inline void light(uint8_t r, uint8_t g, uint8_t b) { digitalWrite(LIGHT_PIN, (r + g + b) > 0); }
#endif
#if defined(CONFIG_IDF_TARGET_ESP32C3) || defined(CONFIG_IDF_TARGET_ESP32C6)
const int BOOT_BUTTON = 9;
#elif defined(CONFIG_IDF_TARGET_ESP32C5)
const int BOOT_BUTTON = 28;
#else
const int BOOT_BUTTON = 0;
#endif
