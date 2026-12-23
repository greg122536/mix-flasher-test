// Simon says: watch the lights, then press the buttons in the same order.
// Wiring (Uno unplugged): LEDs on pins 2,3,4,5 (each through a 220 ohm resistor to GND),
// buttons on pins 6,7,8,9 (other leg to GND), passive buzzer on pin 10 (other leg to GND).
const byte LEDS[4] = {2, 3, 4, 5};
const byte BUTTONS[4] = {6, 7, 8, 9};
const int NOTES[4] = {262, 330, 392, 523};
const byte BUZZER = 10;
byte seq[64];
byte level = 0;

void flash(byte i, int ms) {
  digitalWrite(LEDS[i], HIGH);
  tone(BUZZER, NOTES[i], ms);
  delay(ms);
  digitalWrite(LEDS[i], LOW);
  delay(80);
}

int waitButton() {
  unsigned long start = millis();
  while (millis() - start < 4000) {
    for (byte i = 0; i < 4; i++) {
      if (digitalRead(BUTTONS[i]) == LOW) {
        flash(i, 200);
        while (digitalRead(BUTTONS[i]) == LOW) {}
        delay(30);
        return i;
      }
    }
  }
  return -1;  // too slow
}

void lose() {
  Serial.print(F("Game over! You reached level "));
  Serial.println(level);
  for (byte k = 0; k < 3; k++) {
    for (byte i = 0; i < 4; i++) digitalWrite(LEDS[i], HIGH);
    tone(BUZZER, 110, 250);
    delay(300);
    for (byte i = 0; i < 4; i++) digitalWrite(LEDS[i], LOW);
    delay(200);
  }
  level = 0;
  delay(1000);
}

void setup() {
  Serial.begin(9600);
  for (byte i = 0; i < 4; i++) {
    pinMode(LEDS[i], OUTPUT);
    pinMode(BUTTONS[i], INPUT_PULLUP);
  }
  randomSeed(analogRead(A5));
  Serial.println(F("Simon says: repeat the pattern!"));
}

void loop() {
  if (level < sizeof(seq)) seq[level++] = random(4);
  delay(600);
  for (byte i = 0; i < level; i++) flash(seq[i], max(120, 400 - level * 15));
  for (byte i = 0; i < level; i++) {
    if (waitButton() != seq[i]) {
      lose();
      return;
    }
  }
  Serial.print(F("Level "));
  Serial.print(level);
  Serial.println(F(" done"));
}
