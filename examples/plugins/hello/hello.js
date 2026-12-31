// Appends a greeting to hello.log in this folder. Needs Node.js.
const fs = require("node:fs");

const { values } = JSON.parse(fs.readFileSync(0, "utf8"));
if (!values.who) {
  console.error("Enter a name in the button's settings.");
  process.exit(1);
}
fs.appendFileSync("hello.log", `Hello, ${values.who}!\n`);
