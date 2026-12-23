// Reaction game: when the light turns green, press the BOOT button as fast as you can.
// Nothing to wire. Times appear in Mix Flasher (serial, 115200).
#include "board_light.h"
unsigned long best = 0;

void setup() {
  Serial.begin(115200);
  lightBegin();
  pinMode(BOOT_BUTTON, INPUT_PULLUP);
  Serial.println("Press BOOT when the light turns green.");
}

bool down() { return digitalRead(BOOT_BUTTON) == LOW; }

void loop() {
  light(255, 0, 0);
  unsigned long wait = 1500 + esp_random() % 3500, start = millis();
  while (millis() - start < wait) {
    if (down()) {
      Serial.println("Too early!");
      light(255, 0, 255);
      while (down()) delay(5);
      delay(800);
      return;
    }
  }
  light(0, 255, 0);
  unsigned long on = millis();
  while (!down()) {
    if (millis() - on > 3000) {
      Serial.println("Missed it.");
      return;
    }
  }
  unsigned long t = millis() - on;
  if (!best || t < best) best = t;
  Serial.printf("Your time: %lu ms   best: %lu ms\n", t, best);
  light(0, 0, 0);
  while (down()) delay(5);
  delay(1200);
}
