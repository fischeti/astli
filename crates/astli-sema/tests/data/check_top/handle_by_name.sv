// A handle connected by `.name` takes only one of its port's class, or of a
// class that extends it, as one connected by expression does.
package p;
  class packet;
  endclass
  class long_packet extends packet;
  endclass
  class other;
  endclass
endpackage

module sub import p::*; (input packet kept, input packet given);
endmodule

module top import p::*; ();
  long_packet kept;
  other given;
  sub u_sub (.kept, .given);
endmodule
