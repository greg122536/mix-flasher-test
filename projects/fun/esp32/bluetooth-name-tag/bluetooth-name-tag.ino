// Bluetooth name tag: the board shows up in your phone's Bluetooth list with a name you pick.
// Type a new name in Mix Flasher's serial box (115200) and press Enter. Saved on the board.
#include <BLEDevice.h>
#include <BLEAdvertising.h>
#include <Preferences.h>
#include "board_light.h"
Preferences prefs;

void advertise(const String &name) {
  BLEDevice::deinit(false);
  BLEDevice::init(name.c_str());
  BLEAdvertising *adv = BLEDevice::getAdvertising();
  BLEAdvertisementData data;
  data.setName(name.c_str());
  adv->setAdvertisementData(data);
  adv->start();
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
