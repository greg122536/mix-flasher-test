// Wi-Fi channel counter: listens on each channel for half a second and counts the packets, so
// you can see how busy each one really is. It only counts: nothing is stored, decoded or sent.
// Results appear in a serial monitor (115200). 2.4 GHz only.
#include <WiFi.h>
#include <esp_wifi.h>
#include "board_light.h"

volatile uint32_t management = 0, data = 0, other = 0;

void onPacket(void *, wifi_promiscuous_pkt_type_t type) {
  if (type == WIFI_PKT_MGMT) management++;
  else if (type == WIFI_PKT_DATA) data++;
  else other++;
}

void setup() {
  Serial.begin(115200);
  lightBegin();
  WiFi.mode(WIFI_STA);
  WiFi.disconnect();
  esp_wifi_set_promiscuous_rx_cb(onPacket);
  esp_wifi_set_promiscuous(true);
}

void loop() {
  Serial.println("\nchannel  packets per second (management + data + other)");
  uint32_t most = 0;
  for (int ch = 1; ch <= 13; ch++) {
    if (esp_wifi_set_channel(ch, WIFI_SECOND_CHAN_NONE) != ESP_OK) continue;
    management = data = other = 0;
    delay(500);
    uint32_t total = (management + data + other) * 2;
    most = max(most, total);
    Serial.printf("%4d %6lu  (%lu + %lu + %lu) ", ch, (unsigned long)total, (unsigned long)management * 2,
                  (unsigned long)data * 2, (unsigned long)other * 2);
    for (uint32_t k = 0; k < min(total / 20, (uint32_t)40); k++) Serial.print('#');
    Serial.println();
  }
  int busy = min(most / 2, (uint32_t)255);
  light(busy, 255 - busy, 0);
}
