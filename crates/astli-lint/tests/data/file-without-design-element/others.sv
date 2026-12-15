// Each of these is a design element as much as a module is.
package others_pkg;
endpackage
interface others_if;
endinterface
program others_prog;
endprogram
primitive others_udp (output o, input i);
  table
    0 : 0;
    1 : 1;
  endtable
endprimitive
checker others_checker;
endchecker
config others_cfg;
  design others;
endconfig
