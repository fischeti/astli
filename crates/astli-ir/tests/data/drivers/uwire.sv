// A `uwire` is a net, but may have one driver only: an assignment, a gate, an
// output or its own initialiser, whatever each drives. One of an interface is
// compared with what each module the interface is given to drives. Apart, two
// drive none of it twice, and a net of another type may have many.
interface bus_if;
  uwire ready;
endinterface

module leaf (output logic o, bus_if bus);
  assign o = 1'b0;
  assign bus.ready = 1'b1;
endmodule

module top #(parameter bit Extra = 1) (input logic a, b, output uwire port, output wire many);
  uwire first = a, twice, joined, gated;
  uwire [3:0] parts, overlap, lanes;
  bus_if bus ();
  assign first = b;
  assign twice = 1'b0;
  assign twice = 1'b0;
  leaf u_leaf (.o(joined), .bus);
  assign joined = b;
  and g_and (gated, a, b);
  if (Extra) begin : g_extra
    assign gated = a;
  end else begin : g_none
    assign twice = a;
  end
  assign parts[1:0] = 2'b00, parts[3:2] = 2'b11;
  assign overlap[2:0] = 3'b000, overlap[3:2] = 2'b11;
  for (genvar i = 0; i < 4; i++) begin : g_lane
    assign lanes[i] = a;
  end
  assign port = a, port = b;
  assign many = a, many = b;
  assign bus.ready = a;
endmodule
