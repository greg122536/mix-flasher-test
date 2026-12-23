// Theremin: move your hand over the ultrasonic sensor to play notes.
// Wiring: HC-SR04 VCC=5V, GND, Trig=2, Echo=3. Passive buzzer + on pin 8, - to GND.
const byte TRIG = 2, ECHO = 3, BUZZER = 8;
// A pentatonic scale, so every position sounds nice.
const int SCALE[] = {262, 294, 330, 392, 440, 523, 587, 659, 784, 880, 1047};
const byte N = sizeof(SCALE) / sizeof(SCALE[0]);

long readCm() {
  digitalWrite(TRIG, LOW);
  delayMicroseconds(2);
  digitalWrite(TRIG, HIGH);
  delayMicroseconds(10);
  digitalWrite(TRIG, LOW);
  long us = pulseIn(ECHO, HIGH, 20000);
  return us == 0 ? -1 : us / 58;
}

void setup() {
  pinMode(TRIG, OUTPUT);
  pinMode(ECHO, INPUT);
}

void loop() {
  long cm = readCm();
  if (cm > 3 && cm < 50) {
    byte i = map(cm, 3, 50, N - 1, 0);
    tone(BUZZER, SCALE[i]);
  } else {
    noTone(BUZZER);
  }
  delay(40);
}
