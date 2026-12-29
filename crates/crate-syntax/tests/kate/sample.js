// Comment here
import { a } from './mod.js';
export const x = 42;
class Foo extends Bar {
  constructor(name) { super(name); this.name = name; }
  async run() { await fetch(`url ${this.name}`); return null; }
}
function add(a, b) {
  if (a === b) { return true; } else { throw new Error("bad"); }
  for (let i = 0; i < 10; i++) { console.log(i); }
}
var re = /ab+c/g, y = undefined, z = typeof x;
