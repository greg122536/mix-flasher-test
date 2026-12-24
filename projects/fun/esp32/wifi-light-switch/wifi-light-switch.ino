// Wi-Fi light switch: the board makes its own little Wi-Fi network. Join it with your phone,
// open http://192.168.4.1 and pick a colour for the board's light.
// The network password is made fresh each time the board starts and shown in Mix Flasher
// (serial, 115200). Nothing about your home Wi-Fi is stored on the board.
#include <WiFi.h>
#include <WebServer.h>
#include "board_light.h"

WebServer server(80);
char ssid[32], pass[16];

const char PAGE[] PROGMEM = R"(<!doctype html><meta name=viewport content="width=device-width">
<title>Light</title><style>body{background:#111;color:#eee;font:20px sans-serif;text-align:center}
a{display:block;margin:14px auto;width:70%;padding:18px;border-radius:14px;color:#000;text-decoration:none}</style>
<h2>Board light</h2>
<a href=/c?r=255&g=0&b=0 style=background:#f44>Red</a>
<a href=/c?r=0&g=255&b=0 style=background:#4f4>Green</a>
<a href=/c?r=0&g=80&b=255 style=background:#48f>Blue</a>
<a href=/c?r=255&g=180&b=0 style=background:#fb0>Gold</a>
<a href=/c?r=0&g=0&b=0 style=background:#666;color:#fff>Off</a>)";

void setup() {
  Serial.begin(115200);
  lightBegin();
  uint32_t id = (uint32_t)ESP.getEfuseMac();
  snprintf(ssid, sizeof ssid, "MixFlasher-%04X", (unsigned)(id & 0xFFFF));
  snprintf(pass, sizeof pass, "%08lu", (unsigned long)(esp_random() % 100000000UL));
  WiFi.softAP(ssid, pass);
  server.on("/", [] { server.send(200, "text/html", PAGE); });
  server.on("/c", [] {
    light(server.arg("r").toInt(), server.arg("g").toInt(), server.arg("b").toInt());
    server.sendHeader("Location", "/");
    server.send(303);
  });
  server.begin();
  light(0, 40, 0);
}

void loop() {
  server.handleClient();
  static unsigned long last;
  if (millis() - last > 5000) {
    last = millis();
    Serial.printf("WIFI %s PASSWORD %s ADDRESS http://192.168.4.1\n", ssid, pass);
    Serial.printf("Open http://%s/\n", WiFi.softAPIP().toString().c_str());
  }
}
