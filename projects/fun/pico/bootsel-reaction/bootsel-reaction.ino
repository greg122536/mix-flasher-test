// Reaction game using the Pico's own BOOTSEL button: when the LED comes on, press BOOTSEL.
// Nothing to wire. Times appear in Mix Flasher (serial).
unsigned long best = 0;

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  digitalWrite(LED_BUILTIN, LOW);
  unsigned long wait = random(1500, 5000), start = millis();
  while (millis() - start < wait) {
    if (BOOTSEL) {
      Serial.println("Too early!");
      while (BOOTSEL) delay(5);
      delay(800);
      return;
    }
  }
  digitalWrite(LED_BUILTIN, HIGH);
  unsigned long on = millis();
  while (!BOOTSEL) {
    if (millis() - on > 3000) {
      Serial.println("Missed it.");
      return;
    }
  }
  unsigned long t = millis() - on;
  if (!best || t < best) best = t;
  Serial.printf("Your time: %lu ms   best: %lu ms\n", t, best);
  while (BOOTSEL) delay(5);
  delay(1000);
}
