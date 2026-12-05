// Braces hold constraints, rather than a concatenation, if what they start
// with no expression does: a keyword, or braces holding constraints. A set
// may be empty.
class C;
  constraint c { if (m) { foreach (a[i]) {} } }
  constraint d { if (m) { if (m) {} } }
  constraint e { x -> { { soft y; } } }
  constraint f { if (m) { {} } else { disable soft z; } }
  constraint g { {a, b} == 2'b01; {{a}} == c; }
endclass
