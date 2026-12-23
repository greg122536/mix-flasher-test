// Radar: a servo sweeps the ultrasonic sensor and draws what it sees in the serial monitor.
// Wiring: servo signal (orange)=9, red=5V, brown=GND. HC-SR04 Trig=2, Echo=3. Tape the sensor
// on top of the servo arm. Open the serial monitor (or plotter) at 9600.
#include <Servo.h>
Servo s;
const byte TRIG = 2, ECHO = 3;

long readCm() {
  digitalWrite(TRIG, LOW);
  delayMicroseconds(2);
  digitalWrite(TRIG, HIGH);
  delayMicroseconds(10);
  digitalWrite(TRIG, LOW);
  long us = pulseIn(ECHO, HIGH, 25000);
  return us == 0 ? 400 : us / 58;
}

void scanTo(int from, int to, int step) {
  for (int a = from; a != to; a += step) {
    s.write(a);
    delay(25);
    long cm = readCm();
    Serial.print(a);
    Serial.print(F(" deg "));
    int bars = cm >= 100 ? 0 : (100 - cm) / 3;
    for (int i = 0; i < bars; i++) Serial.print('#');
    Serial.print(' ');
    Serial.print(cm);
    Serial.println(F(" cm"));
  }
}

void setup() {
  Serial.begin(9600);
  pinMode(TRIG, OUTPUT);
  pinMode(ECHO, INPUT);
  s.attach(9);
}

void loop() {
  scanTo(15, 165, 3);
  scanTo(165, 15, -3);
}
