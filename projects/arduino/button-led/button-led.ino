// Button and LED.
// Wiring (Uno): push button from pin 2 to GND. LED long leg -> 220 ohm resistor -> pin 8; short leg -> GND.
// Hold the button and the LED lights. Never wire an LED to a pin without the resistor.

const int BUTTON = 2;
const int LED = 8;

void setup() {
  pinMode(BUTTON, INPUT_PULLUP);   // reads HIGH when not pressed, LOW when pressed
  pinMode(LED, OUTPUT);
}

void loop() {
  digitalWrite(LED, digitalRead(BUTTON) == LOW ? HIGH : LOW);
}
