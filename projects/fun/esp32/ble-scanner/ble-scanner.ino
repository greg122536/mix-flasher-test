// Bluetooth scanner: lists the Bluetooth LE devices around you with their name (if they send
// one) and signal strength, strongest first. It only listens to what they announce; it never
// connects. Addresses are shortened.
// Results appear in a serial monitor (115200).
// Works with the ESP32 board package 3.x and 4.x.
#include "board_light.h"
#if ESP_ARDUINO_VERSION_MAJOR >= 4
#include <BLE.h>
#else
#include <BLEDevice.h>
#include <BLEScan.h>
#endif

void show(int rssi, const String &address, const String &name) {
  Serial.printf("%4d dBm  ..%s  %s\n", rssi, address.substring(address.length() - 5).c_str(), name.c_str());
}

void setup() {
  Serial.begin(115200);
  lightBegin();
#if ESP_ARDUINO_VERSION_MAJOR >= 4
  if (!BLE.begin("")) Serial.println("Bluetooth didn't start.");
#else
  BLEDevice::init("");
#endif
}

void loop() {
  light(0, 0, 80);
  const int MAX = 40;
  int rssi[MAX];
  String address[MAX], name[MAX];
  int n = 0;
#if ESP_ARDUINO_VERSION_MAJOR >= 4
  BLEScan scan = BLE.getScan();
  scan.setActiveScan(false);
  BLEScan::Results results = scan.startBlocking(5000);
  for (const BLEAdvertisedDevice &d : results) {
    if (n == MAX) break;
    rssi[n] = d.getRSSI();
    address[n] = d.getAddress().toString();
    name[n] = d.haveName() ? d.getName() : String("(no name)");
    n++;
  }
#else
  BLEScan *scan = BLEDevice::getScan();
  scan->setActiveScan(false);
  BLEScanResults *results = scan->start(5, false);
  for (int i = 0; i < results->getCount() && n < MAX; i++) {
    BLEAdvertisedDevice d = results->getDevice(i);
    rssi[n] = d.getRSSI();
    address[n] = d.getAddress().toString().c_str();
    name[n] = d.haveName() ? String(d.getName().c_str()) : String("(no name)");
    n++;
  }
  scan->clearResults();
#endif
  light(0, 30, 0);
  Serial.printf("\n%d Bluetooth devices nearby\n", n);
  for (int shown = 0; shown < n; shown++) {
    int best = 0;
    for (int i = 1; i < n; i++)
      if (rssi[i] > rssi[best]) best = i;
    show(rssi[best], address[best], name[best]);
    rssi[best] = -1000;
  }
  delay(3000);
}
