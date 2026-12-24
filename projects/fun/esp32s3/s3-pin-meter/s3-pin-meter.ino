// Pin meter: shows the voltage and HIGH/LOW on 6 pins, a few times a second. A rough little
// voltmeter for your own circuits.
//
// Parts: jumper wires (and the circuit you want to look at).
// Wiring: probe wires to GPIO 1, 2, 4, 5, 6, 7; join the circuit's GND to the board's GND.
// ONLY 0 to 3.3 V: more than that (5 V, batteries over 3.3 V, mains) destroys the board.
// Results: a serial monitor, 115200.
#include "board_light.h"
#include "link.h"

const int PINS[] = { 1, 2, 4, 5, 6, 7 };

void setup() {
  linkBegin(115200);
  lightBegin();
  for (int p : PINS) pinMode(p, INPUT);
  analogReadResolution(12);
}

void loop() {
  linkLine();
  for (int p : PINS) {
    uint32_t mv = analogReadMilliVolts(p);
    out.printf("GPIO%d %4.2fV %s  ", p, mv / 1000.0, mv > 2000 ? "HIGH" : mv < 800 ? "low " : "?   ");
  }
  out.println();
  delay(500);
}
