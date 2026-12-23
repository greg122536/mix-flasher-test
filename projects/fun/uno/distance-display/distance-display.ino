// Distance meter: the ultrasonic sensor measures, the LCD shows centimetres and a bar.
// Wiring: LCD1602 RS=7, E=8, D4=9, D5=10, D6=11, D7=12, plus a 10k potentiometer for contrast
// (as in the kit's LCD lesson). HC-SR04: VCC=5V, GND, Trig=2, Echo=3.
#include <LiquidCrystal.h>
LiquidCrystal lcd(7, 8, 9, 10, 11, 12);
const byte TRIG = 2, ECHO = 3;

long readCm() {
  digitalWrite(TRIG, LOW);
  delayMicroseconds(2);
  digitalWrite(TRIG, HIGH);
  delayMicroseconds(10);
  digitalWrite(TRIG, LOW);
  long us = pulseIn(ECHO, HIGH, 30000);
  return us == 0 ? -1 : us / 58;
}

void setup() {
  pinMode(TRIG, OUTPUT);
  pinMode(ECHO, INPUT);
  lcd.begin(16, 2);
  lcd.print(F("Distance meter"));
  delay(800);
}

void loop() {
  long cm = readCm();
  lcd.clear();
  if (cm < 0 || cm > 400) {
    lcd.print(F("Out of range"));
  } else {
    lcd.print(cm);
    lcd.print(F(" cm"));
    lcd.setCursor(0, 1);
    int bars = constrain(16 - cm / 10, 0, 16);
    for (int i = 0; i < bars; i++) lcd.write(byte(255));
  }
  delay(200);
}
