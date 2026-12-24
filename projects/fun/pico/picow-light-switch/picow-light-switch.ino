// Wi-Fi light switch for the Pico W / Pico 2 W: it makes its own Wi-Fi network. Join it with
// your phone, open http://192.168.42.1 and switch the LED on and off.
// The password is made fresh each start and shown in Mix Flasher (serial).
#include <WiFi.h>
#include <WebServer.h>
WebServer server(80);
char ssid[32], pass[16];
bool on = false;

void page() {
  String h = "<!doctype html><meta name=viewport content='width=device-width'><body style='background:#111;color:#eee;font:22px sans-serif;text-align:center'><h2>Pico light is ";
  h += on ? "ON" : "OFF";
  h += "</h2><a href=/t style='display:block;margin:20px auto;width:60%;padding:20px;border-radius:14px;background:#4af;color:#000;text-decoration:none'>Switch</a>";
  server.send(200, "text/html", h);
}

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);
  snprintf(ssid, sizeof ssid, "MixFlasher-Pico-%04X", (unsigned)(rp2040.hwrand32() & 0xFFFF));
  snprintf(pass, sizeof pass, "%08lu", (unsigned long)(rp2040.hwrand32() % 100000000UL));
  WiFi.mode(WIFI_AP);
  WiFi.beginAP(ssid, pass);
  server.on("/", page);
  server.on("/t", [] {
    on = !on;
    digitalWrite(LED_BUILTIN, on);
    server.sendHeader("Location", "/");
    server.send(303);
  });
  server.begin();
}

void loop() {
  server.handleClient();
  static unsigned long last;
  if (millis() - last > 5000) {
    last = millis();
    Serial.printf("WIFI %s PASSWORD %s ADDRESS http://%s\n", ssid, pass, WiFi.softAPIP().toString().c_str());
    Serial.printf("Open http://%s/\n", WiFi.softAPIP().toString().c_str());
  }
}
