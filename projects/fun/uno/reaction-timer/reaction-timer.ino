// Reaction timer: wait for the light, then press the button as fast as you can.
// Wiring: button from pin 2 to GND. Uses the built-in "L" LED, so nothing else is needed.
// Open the serial monitor at 9600 to see your times.
const byte BUTTON = 2;
unsigned long best = 0;

void setup() {
  Serial.begin(9600);
  pinMode(LED_BUILTIN, OUTPUT);
  pinMode(BUTTON, INPUT_PULLUP);
  randomSeed(analogRead(A5));
  Serial.println(F("Reaction timer. Press the button when the light comes on."));
}

void loop() {
  digitalWrite(LED_BUILTIN, LOW);
  unsigned long wait = random(1500, 5000);
  unsigned long start = millis();
  while (millis() - start < wait) {
    if (digitalRead(BUTTON) == LOW) {
      Serial.println(F("Too early! Wait for the light."));
      while (digitalRead(BUTTON) == LOW) {}
      delay(500);
      return;
    }
  }
  digitalWrite(LED_BUILTIN, HIGH);
  unsigned long on = millis();
  while (digitalRead(BUTTON) == HIGH) {
    if (millis() - on > 3000) {
      Serial.println(F("Missed it."));
      return;
    }
  }
  unsigned long t = millis() - on;
  if (best == 0 || t < best) best = t;
  Serial.print(F("Your time: "));
  Serial.print(t);
  Serial.print(F(" ms   best: "));
  Serial.print(best);
  Serial.println(F(" ms"));
  while (digitalRead(BUTTON) == LOW) {}
  delay(1000);
}
