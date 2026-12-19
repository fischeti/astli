// What sema cannot see, it concludes nothing from: a port list it could not
// lower, which it says it does not read, a module a region it could not
// parse may declare, a name up the instance tree. That region stands at the
// top of the file, where it may declare any name, so even `nope` is not
// undeclared.
module open_ports (.a(x), input logic b);
endmodule

+ hidden;

module m;
  wire a;
  open_ports u_open (.c(a));
  hidden u_hidden (a, a);
  assign a = top.u.sig;
  assign a = nope;
endmodule
