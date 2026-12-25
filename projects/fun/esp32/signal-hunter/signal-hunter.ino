// Wi-Fi hot and cold: type the name of your own Wi-Fi network in a serial monitor (115200),
// then walk around. The board's light blinks faster as you get closer to the router, and a bar
// shows the signal. Good for finding a hidden router, a repeater, or the best spot for a device.
// Works with the ESP32 board package 3.x and 4.x.
#include <WiFi.h>
#include "board_light.h"

String target;
int rssi = -100;
unsigned long lastScan = 0;

void setup() {
  Serial.begin(115200);
  lightBegin();
  WiFi.mode(WIFI_STA);
  WiFi.disconnect();
  Serial.println("Type the name of your Wi-Fi network and press Enter.");
}

void loop() {
  if (Serial.available()) {
    String line = Serial.readStringUntil('\n');
    line.trim();
    if (line.length()) {
      target = line;
      Serial.printf("Hunting for \"%s\".\n", target.c_str());
    }
  }
  if (!target.length()) return;
  if (millis() - lastScan > 1500) {
    lastScan = millis();
    int n = WiFi.scanNetworks();
    int best = -100;
    for (int i = 0; i < n; i++)
      if (WiFi.SSID(i) == target && WiFi.RSSI(i) > best) best = WiFi.RSSI(i);
    WiFi.scanDelete();
    rssi = best;
    if (best <= -100) {
      Serial.println("Can't hear it here. Keep walking.");
    } else {
      int bars = constrain(map(best, -95, -30, 0, 30), 0, 30);
      const char *word = best > -45 ? "HOT!" : best > -60 ? "warm" : best > -75 ? "cool" : "cold";
      Serial.printf("%4d dBm [", best);
      for (int b = 0; b < 30; b++) Serial.print(b < bars ? '#' : ' ');
      Serial.printf("] %s\n", word);
    }
  }
  // Blink: slow when far, fast when close.
  int period = rssi <= -100 ? 2000 : map(constrain(rssi, -95, -30), -95, -30, 1200, 80);
  bool on = (millis() / (unsigned long)period) % 2;
  light(on ? 80 : 0, on ? 20 : 0, 0);
}
