// Bluetooth tracker finder: warns about item trackers near you (Apple AirTag and other Find My
// tags away from their owner, Tile, Samsung SmartTag, Google Find My Device tags), and how long
// each has been around. One that stays near you for 10 minutes or more, while you move, may be
// following you: look in your bag, car and coat. It only listens; it never connects.
// Results appear in a serial monitor (115200). Works with the ESP32 board package 3.x and 4.x.
#include "board_light.h"
#if ESP_ARDUINO_VERSION_MAJOR >= 4
#include <BLE.h>
#else
#include <BLEDevice.h>
#include <BLEScan.h>
#endif

struct Seen {
  String address;
  const char *kind;
  unsigned long first, last;
  int rssi;
};
const int MAX = 24;
Seen seen[MAX];
int count = 0;

bool has16(const uint8_t *p, size_t len, uint16_t uuid) {
  // Any 16-bit service list (0x02, 0x03) or service data (0x16) naming this UUID.
  for (size_t i = 0; i + 1 < len;) {
    uint8_t n = p[i], type = p[i + 1];
    if (n == 0 || i + 1 + n > len) break;
    const uint8_t *d = p + i + 2;
    size_t dl = n - 1;
    if (type == 0x02 || type == 0x03) {
      for (size_t j = 0; j + 1 < dl; j += 2)
        if ((d[j] | (d[j + 1] << 8)) == uuid) return true;
    }
    if (type == 0x16 && dl >= 2 && (d[0] | (d[1] << 8)) == uuid) {
      // Google's Find My Device tags use the Eddystone UUID with frame 0x40 or 0x41.
      if (uuid != 0xFEAA || (dl >= 3 && (d[2] == 0x40 || d[2] == 0x41))) return true;
    }
    i += n + 1;
  }
  return false;
}

const char *tracker(const uint8_t *p, size_t len) {
  for (size_t i = 0; i + 1 < len;) {
    uint8_t n = p[i];
    if (n == 0 || i + 1 + n > len) break;
    // Apple (company 0x004C), Find My "separated from owner" message 0x12.
    if (p[i + 1] == 0xFF && n >= 4 && p[i + 2] == 0x4C && p[i + 3] == 0x00 && p[i + 4] == 0x12) return "Apple Find My tag (AirTag or similar), away from its owner";
    i += n + 1;
  }
  if (has16(p, len, 0xFEED) || has16(p, len, 0xFEEC)) return "Tile";
  if (has16(p, len, 0xFD5A)) return "Samsung SmartTag";
  if (has16(p, len, 0xFEAA)) return "Google Find My Device tag";
  return nullptr;
}

void note(const String &address, const char *kind, int rssi) {
  unsigned long now = millis();
  for (int i = 0; i < count; i++)
    if (seen[i].address == address) {
      seen[i].last = now;
      seen[i].rssi = rssi;
      return;
    }
  int slot = count < MAX ? count++ : 0;
  if (slot == 0 && count == MAX)  // full: replace the one seen longest ago
    for (int i = 1; i < MAX; i++)
      if (seen[i].last < seen[slot].last) slot = i;
  seen[slot] = {address, kind, now, now, rssi};
}

void setup() {
  Serial.begin(115200);
  lightBegin();
#if ESP_ARDUINO_VERSION_MAJOR >= 4
  if (!BLE.begin("")) Serial.println("Bluetooth didn't start.");
#else
  BLEDevice::init("");
#endif
  Serial.println("Looking for item trackers. Carry the board with you for a while.");
}

void loop() {
  light(0, 0, 60);
#if ESP_ARDUINO_VERSION_MAJOR >= 4
  BLEScan scan = BLE.getScan();
  scan.setActiveScan(false);
  BLEScan::Results results = scan.startBlocking(5000);
  for (const BLEAdvertisedDevice &d : results) {
    const char *k = tracker(d.getPayload(), d.getPayloadLength());
    if (k) note(d.getAddress().toString(), k, d.getRSSI());
  }
#else
  BLEScan *scan = BLEDevice::getScan();
  scan->setActiveScan(false);
  BLEScanResults *results = scan->start(5, false);
  for (int i = 0; i < results->getCount(); i++) {
    BLEAdvertisedDevice d = results->getDevice(i);
    const char *k = tracker(d.getPayload(), d.getPayloadLength());
    if (k) note(String(d.getAddress().toString().c_str()), k, d.getRSSI());
  }
  scan->clearResults();
#endif
  unsigned long now = millis();
  int near = 0, long_time = 0;
  Serial.println("\nTrackers heard in the last 2 minutes:");
  for (int i = 0; i < count; i++) {
    if (now - seen[i].last > 120000UL) continue;
    near++;
    unsigned long mins = (seen[i].last - seen[i].first) / 60000UL;
    if (mins >= 10) long_time++;
    Serial.printf("  %-58s %4d dBm  around for %lu min%s\n", seen[i].kind, seen[i].rssi, mins, mins >= 10 ? "  <- still with you" : "");
  }
  if (!near) Serial.println("  none");
  if (long_time) {
    Serial.println("A tracker has stayed near you for 10+ minutes. If you've been moving and it isn't yours");
    Serial.println("or a companion's, search your things. Stronger signal (closer to 0 dBm) means closer.");
    light(80, 0, 0);
  } else {
    light(near ? 40 : 0, near ? 30 : 30, 0);
  }
  delay(2000);
}
