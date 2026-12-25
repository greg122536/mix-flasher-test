// Mouse jiggler: plug the Pico into your own computer and it nudges the mouse one pixel every
// 30 seconds, so the screen doesn't lock or go to sleep while you watch, read or download.
// Press BOOTSEL to switch it on and off; the Pico's LED is on while it's jiggling.
// Nothing to wire. Don't use it to get round a work computer's lock rules.
#include <Mouse.h>

bool on = true;
unsigned long last = 0;

void setup() {
  pinMode(LED_BUILTIN, OUTPUT);
  Mouse.begin();
}

void loop() {
  if (BOOTSEL) {
    on = !on;
    while (BOOTSEL) delay(10);
  }
  digitalWrite(LED_BUILTIN, on);
  if (on && millis() - last > 30000) {
    last = millis();
    Mouse.move(1, 0);
    delay(50);
    Mouse.move(-1, 0);
  }
  delay(10);
}
