// Bluetooth name tag: the board shows up in your phone's Bluetooth list with a name you pick.
// Type a new name in a serial monitor at 115200 (for example: arduino-cli monitor -p /dev/ttyUSB0 -c baudrate=115200) and press Enter. Saved on the board.
// Works with the ESP32 board package 3.x (BLEDevice) and 4.x (the new BLE library).
#include <Preferences.h>
#include "board_light.h"
#if ESP_ARDUINO_VERSION_MAJOR >= 4
#include <BLE.h>
#else
#include <BLEDevice.h>
#include <BLEAdvertising.h>
#endif
Preferences prefs;

void advertise(const String &name) {
#if ESP_ARDUINO_VERSION_MAJOR >= 4
  if (!BLE.isInitialized() && !BLE.begin(name)) {
    Serial.println("Bluetooth didn't start.");
    return;
  }
  BLEAdvertising adv = BLE.getAdvertising();
  adv.stop();
  BLEAdvertisementData data;
  data.setFlags(BLEAdvFlag::GeneralDisc | BLEAdvFlag::BrEdrNotSupported);
  data.setName(name);
  adv.setAdvertisementData(data);
  adv.start();
#else
  BLEDevice::deinit(false);
  BLEDevice::init(name.c_str());
  BLEAdvertising *adv = BLEDevice::getAdvertising();
  BLEAdvertisementData data;
  data.setName(name.c_str());
  adv->setAdvertisementData(data);
  adv->start();
#endif
  Serial.printf("Now showing as: %s\n", name.c_str());
}

void setup() {
  Serial.begin(115200);
  lightBegin();
  prefs.begin("nametag");
  advertise(prefs.getString("name", "Mix Flasher board"));
}

void loop() {
  if (Serial.available()) {
    String name = Serial.readStringUntil('\n');
    name.trim();
    if (name.length() > 0 && name.length() <= 26) {
      prefs.putString("name", name);
      advertise(name);
    } else {
      Serial.println("Names can be 1 to 26 characters.");
    }
  }
  light(0, 0, (millis() / 8) % 255);
  delay(20);
}
