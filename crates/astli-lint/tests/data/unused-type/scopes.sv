// What a package or a class declares is for whatever reaches it, so it is
// not reported; an interface's and a program's are like a module's. A type
// an interface declares is used by a module through a port of it.
package p;
  typedef logic [1:0] unused_here_t;
  typedef logic [1:0] spare_t;
endpackage

class c;
  typedef logic [1:0] inner_t;
endclass

interface bus_if;
  typedef logic [7:0] data_t;
  typedef logic [7:0] spare_t;
  data_t data;
endinterface

program prog;
  typedef logic [1:0] spare_t;
endprogram

module user (bus_if bus);
  bus.data_t d;
endmodule
