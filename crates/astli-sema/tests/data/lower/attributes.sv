// Attributes stay on what they are written on, in order: a design unit, a
// port of either style, each name of a declaration, an instance, a process
// apart from its statement, a statement. An enum's members take none of
// their declaration's.
(* top *) (* style = "flat", top = 0 *)
module m #(parameter int W = 4) (
  (* keep *) input logic clk, input logic [W-1:0] d,
  output logic [W-1:0] q
);
  (* keep, depth = W * 2 *) logic [W-1:0] r, s;
  (* keep = "true" *) wire w = r[0];
  (* width = W *) localparam int P = 1;
  (* enc = "onehot" *) typedef enum logic { A, B } state_e;
  (* enc *) enum logic { C, D } state;

  (* noinline *) function automatic logic f(
    (* unused *) input logic a
  );
    (* own *) logic x;
    return a;
  endfunction

  (* dont_touch *) sub u0 (.a(r[0])), u1 (.a(r[1]));
  (* gate *) and g (w, r[0], r[1]);

  (* seq *) always_ff @(posedge clk) (* block *) begin : seq
    (* full_case, parallel_case *) case (r)
      0: (* arm *) s <= d;
      default: (* named *) if (d[0]) s <= r;
    endcase
  end

  (* item *) assert property (@(posedge clk) r == s);
  (* labelled *) lbl: assert property (@(posedge clk) r == s);
  (* deferred *) assert #0 (r == s);

  for (genvar i = 0; i < 2; i++) begin : g_bit
    (* bit_index = i *) logic x;
  end

  assign q = s;
endmodule

(* ext *) module non_ansi(a, b);
  (* first *) input a;
  (* second *) wire a;
  (* third *) output b;
endmodule

module sub(input logic a);
endmodule

(* bus *) interface bus_if;
  (* keep *) logic valid;
endinterface

module user((* port *) bus_if bus);
  (* inst *) bus_if inner ();
  (* handle *) virtual bus_if held;
endmodule
