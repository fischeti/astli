// An interface port left unconnected in a generate block the top builds is
// an error there, and says nothing in one it does not.
interface bus_if;
  logic req;
endinterface

module s (bus_if b);
endmodule

module top;
  if (1) begin : gen_built
    s u_built ();
  end
  if (0) begin : gen_not_built
    s u_not_built ();
  end
endmodule
