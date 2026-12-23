// Serial hello: prints a counter every second and echoes back whatever you type.
// Open the serial monitor at 9600 baud. Nothing to wire.

unsigned long count = 0;
unsigned long last = 0;

void setup() {
  Serial.begin(9600);
  Serial.println(F("Hello from the Uno. Type something and press Enter."));
}

void loop() {
  if (millis() - last >= 1000) {
    last = millis();
    Serial.print(F("Running for "));
    Serial.print(++count);
    Serial.println(F(" s"));
  }
  while (Serial.available()) {
    Serial.write(Serial.read());
  }
}
