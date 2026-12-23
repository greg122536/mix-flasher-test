// Electronic dice: press the button, the digit rolls and lands on 1-6.
// Wiring: the single-digit 7-segment display (common cathode, 5161AS in the kit): segments
// a,b,c,d,e,f,g on pins 2,3,4,5,6,7,8, each through a 220 ohm resistor; common pin to GND.
// Button from pin 10 to GND. If your display is common anode, set COMMON_ANODE to true and
// wire the common pin to 5V.
const bool COMMON_ANODE = false;
const byte SEG[7] = {2, 3, 4, 5, 6, 7, 8};
const byte BUTTON = 10;
// bits: a b c d e f g
const byte DIGITS[7] = {0, 0b0110000, 0b1101101, 0b1111001, 0b0110011, 0b1011011, 0b1011111};

void show(byte n) {
  for (byte i = 0; i < 7; i++) {
    bool on = DIGITS[n] & (1 << (6 - i));
    digitalWrite(SEG[i], on != COMMON_ANODE);
  }
}

void setup() {
  for (byte i = 0; i < 7; i++) pinMode(SEG[i], OUTPUT);
  pinMode(BUTTON, INPUT_PULLUP);
  randomSeed(analogRead(A5));
  show(6);
}

void loop() {
  if (digitalRead(BUTTON) == LOW) {
    int d = 30;
    while (d < 300) {
      show(random(1, 7));
      delay(d);
      d += d / 6;
    }
    show(random(1, 7));
    while (digitalRead(BUTTON) == LOW) {}
  }
}
