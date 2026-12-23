// Weather station: temperature and humidity on the LCD, with today's highest and lowest.
// Wiring: LCD1602 RS=7, E=8, D4=9, D5=10, D6=11, D7=12 with the contrast potentiometer.
// DHT11: VCC=5V, GND, data=2.
#include <LiquidCrystal.h>
#include <SimpleDHT.h>
LiquidCrystal lcd(7, 8, 9, 10, 11, 12);
SimpleDHT11 dht(2);
int lo = 100, hi = -100;

void setup() {
  lcd.begin(16, 2);
  lcd.print(F("Weather station"));
}

void loop() {
  byte t = 0, h = 0;
  if (dht.read(&t, &h, NULL) == SimpleDHTErrSuccess) {
    lo = min(lo, (int)t);
    hi = max(hi, (int)t);
    lcd.clear();
    lcd.print(t);
    lcd.print((char)223);
    lcd.print(F("C  "));
    lcd.print(h);
    lcd.print(F("% wet"));
    lcd.setCursor(0, 1);
    lcd.print(F("lo "));
    lcd.print(lo);
    lcd.print(F("  hi "));
    lcd.print(hi);
  }
  delay(2000);  // the DHT11 can only be read every second or so
}
