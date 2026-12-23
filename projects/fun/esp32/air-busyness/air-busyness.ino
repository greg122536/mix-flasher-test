// How busy is the air? Counts the Wi-Fi networks around you every few seconds and colours the
// light from green (quiet) to red (crowded). It only listens: it never joins or sends to them.
// Results appear in Mix Flasher (serial, 115200).
#include <WiFi.h>
#include "board_light.h"

void setup() {
  Serial.begin(115200);
  lightBegin();
  WiFi.mode(WIFI_STA);
  WiFi.disconnect();
}

void loop() {
  int n = WiFi.scanNetworks();
  int perChannel[15] = {0};
  int strongest = -100;
  for (int i = 0; i < n; i++) {
    int ch = WiFi.channel(i);
    if (ch > 0 && ch < 15) perChannel[ch]++;
    strongest = max(strongest, (int)WiFi.RSSI(i));
  }
  Serial.printf("%d networks nearby, strongest %d dBm\n", n, n ? strongest : 0);
  for (int ch = 1; ch <= 13; ch++) {
    Serial.printf("ch %2d ", ch);
    for (int k = 0; k < perChannel[ch]; k++) Serial.print('#');
    Serial.println();
  }
  int busy = constrain(n * 255 / 30, 0, 255);
  light(busy, 255 - busy, 0);
  WiFi.scanDelete();
  delay(4000);
}
