// Night light: the darker the room, the brighter the LED.
// Wiring: photoresistor from 5V to A0, and a 10k resistor from A0 to GND. LED on pin 9
// (a PWM pin) through 220 ohm to GND.
const byte LIGHT = A0, LED = 9;
int smooth = 512;

void setup() {
  Serial.begin(9600);
}

void loop() {
  smooth = (smooth * 7 + analogRead(LIGHT)) / 8;
  int brightness = constrain(map(smooth, 200, 800, 255, 0), 0, 255);
  analogWrite(LED, brightness);
  Serial.print(F("light "));
  Serial.print(smooth);
  Serial.print(F("  led "));
  Serial.println(brightness);
  delay(50);
}
