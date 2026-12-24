// Learn your own TV's (or fan's, or light's) infrared remote and play it back.
//
// Parts: 38 kHz IR receiver (VS1838B or TSOP38238), IR LED, NPN transistor (2N2222 or S8050),
// 1 kΩ and 100 Ω resistors.
// Receiver: VCC -> 3V3, GND -> GND, OUT -> GPIO 4
// Sender:   GPIO 5 -> 1 kΩ -> transistor base; emitter -> GND;
//           3V3 -> 100 Ω -> IR LED long leg, short leg -> transistor collector
// Type in a serial monitor (115200):  learn 1   (then point the remote at the receiver and press
// a button)   send 1   Slots 1 to 8. The BOOT button sends slot 1.
#include <Preferences.h>
#include "board_light.h"
#include "link.h"

const int IN = 4, OUT = 5, MAX = 300, SLOTS = 8;
uint16_t times[MAX];
Preferences prefs;

// Times in microseconds of each burst and pause. The receiver's output is low during a burst.
int record() {
  unsigned long start = millis();
  while (digitalRead(IN) == HIGH) {
    if (millis() - start > 8000) return 0;
    delay(0);
  }
  int n = 0;
  int level = LOW;
  unsigned long mark = micros();
  while (n < MAX) {
    while (digitalRead(IN) == level && micros() - mark < 50000) {}
    unsigned long now = micros();
    if (now - mark >= 50000) break;
    times[n++] = now - mark;
    mark = now;
    level = !level;
  }
  return n;
}

void send(int slot) {
  char key[4];
  snprintf(key, sizeof key, "s%d", slot);
  int n = prefs.getBytes(key, times, sizeof times) / 2;
  if (!n) {
    out.printf("Slot %d is empty. Type: learn %d\n", slot, slot);
    return;
  }
  light(0, 0, 80);
  for (int i = 0; i < n; i++) {
    ledcWrite(OUT, i % 2 == 0 ? 85 : 0);  // bursts are a 38 kHz flicker, one third on
    delayMicroseconds(times[i]);
  }
  ledcWrite(OUT, 0);
  light(0, 30, 0);
  out.printf("Sent slot %d.\n", slot);
}

void setup() {
  linkBegin(115200);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  pinMode(IN, INPUT_PULLUP);
  ledcAttach(OUT, 38000, 8);
  ledcWrite(OUT, 0);
  prefs.begin("ir");
  out.println("Type learn 1 or send 1. BOOT sends slot 1.");
  light(0, 30, 0);
}

void loop() {
  String line = linkLine();
  int slot = line.length() ? line.substring(line.indexOf(' ') + 1).toInt() : 0;
  if (slot >= 1 && slot <= SLOTS && line.startsWith("learn ")) {
    out.println("Point the remote at the receiver and press one button...");
    light(80, 40, 0);
    int n = record();
    if (n < 8) {
      out.println("Nothing useful received. Check the wiring and try again.");
    } else {
      char key[4];
      snprintf(key, sizeof key, "s%d", slot);
      if (prefs.putBytes(key, times, n * 2) == (size_t)n * 2) out.printf("Saved %d bursts and pauses in slot %d.\n", n, slot);
      else out.println("Couldn't save it.");
    }
    light(0, 30, 0);
  } else if (slot >= 1 && slot <= SLOTS && line.startsWith("send ")) {
    send(slot);
  }
  if (bootPressed()) send(1);
}
