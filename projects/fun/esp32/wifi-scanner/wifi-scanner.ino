// Wi-Fi network scanner: lists the networks around you with their channel, signal, security
// and router address, strongest first. It only listens to what routers announce.
// Results appear in a serial monitor (115200). Works with the ESP32 board package 3.x and 4.x.
#include <WiFi.h>
#include "board_light.h"

const char *security(wifi_auth_mode_t m) {
  switch (m) {
    case WIFI_AUTH_OPEN: return "OPEN (no password!)";
    case WIFI_AUTH_WEP: return "WEP (broken, change it)";
    case WIFI_AUTH_WPA_PSK: return "WPA (old)";
    case WIFI_AUTH_WPA2_PSK: return "WPA2";
    case WIFI_AUTH_WPA_WPA2_PSK: return "WPA/WPA2";
    case WIFI_AUTH_WPA2_ENTERPRISE: return "WPA2 Enterprise";
    case WIFI_AUTH_WPA3_PSK: return "WPA3";
    case WIFI_AUTH_WPA2_WPA3_PSK: return "WPA2/WPA3";
    default: return "other";
  }
}

void setup() {
  Serial.begin(115200);
  lightBegin();
  WiFi.mode(WIFI_STA);
  WiFi.disconnect();
}

void loop() {
  light(0, 0, 80);
  int n = WiFi.scanNetworks(false, true);
  light(0, 30, 0);
  Serial.printf("\n%d Wi-Fi networks (signal: -30 great, -67 good, -80 weak)\n", n < 0 ? 0 : n);
  Serial.println(" dBm  ch  security              router             name");
  // scanNetworks already sorts by signal, strongest first.
  for (int i = 0; i < n; i++) {
    String name = WiFi.SSID(i);
    if (name.length() == 0) name = "(hidden)";
    Serial.printf("%4d  %2d  %-20s  %s  %s\n", (int)WiFi.RSSI(i), (int)WiFi.channel(i), security(WiFi.encryptionType(i)), WiFi.BSSIDstr(i).c_str(), name.c_str());
  }
  WiFi.scanDelete();
  delay(5000);
}
