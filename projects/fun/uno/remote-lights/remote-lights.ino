// Remote-control lights: buttons 1, 2 and 3 on the kit's remote switch three LEDs; 0 turns
// them all off. Other buttons print their code, so you can use any remote you own.
// Wiring: IR receiver signal=11, VCC=5V, GND. LEDs on 4, 5, 6 (each 220 ohm to GND).
#include <IRremote.hpp>
const byte LEDS[3] = {4, 5, 6};
// Codes for the Elegoo kit remote (NEC): 1, 2, 3 and 0.
const uint8_t KEYS[3] = {0x0C, 0x18, 0x5E};
const uint8_t KEY_ZERO = 0x16;

void setup() {
  Serial.begin(9600);
  for (byte i = 0; i < 3; i++) pinMode(LEDS[i], OUTPUT);
  IrReceiver.begin(11, ENABLE_LED_FEEDBACK);
  Serial.println(F("Point the remote at the receiver and press 1, 2, 3 or 0."));
}

void loop() {
  if (!IrReceiver.decode()) return;
  uint8_t cmd = IrReceiver.decodedIRData.command;
  bool repeat = IrReceiver.decodedIRData.flags & IRDATA_FLAGS_IS_REPEAT;
  IrReceiver.resume();
  if (repeat) return;
  bool known = false;
  for (byte i = 0; i < 3; i++) {
    if (cmd == KEYS[i]) {
      digitalWrite(LEDS[i], !digitalRead(LEDS[i]));
      known = true;
    }
  }
  if (cmd == KEY_ZERO) {
    for (byte i = 0; i < 3; i++) digitalWrite(LEDS[i], LOW);
    known = true;
  }
  if (!known) {
    Serial.print(F("Button code: 0x"));
    Serial.println(cmd, HEX);
  }
}
