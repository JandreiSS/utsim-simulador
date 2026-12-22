## Belts and floor paths drawn by nodes in Editar, the way roads are laid out in a
## city-builder: the "Esteira desenhada", "Esteira com canaletas", "Corredor desenhado" and
## "Via de empilhadeira" entries of the library arm the "trajeto" tool. Every edit goes through `UtsimTrajetos`
## (`path_godot.rs`, `path_edit.rs`) as a command with undo; the 3D look of the belts and
## ramps is the scene's (`trajeto_malha.gd`).
##
## Drawing:
## - each click puts a node: on a port (the end of a belt, at its height, or the centre of
##   an object), on a node of another route or a point of a floor path, else at an angle
##   in steps of 15° from the last node, else on the grid. The segment being drawn shows
##   its length and slope live; red when it is steeper than the tool allows;
## - PageUp / PageDown raise or lower the next node 10 cm (with Shift, 1 cm): belts start
##   at 0,8 m (a workbench), paths on the floor (a ramp when they go up);
## - [ and ] round the next corner (the radius of the curve, 0,25 m a step);
## - Enter, or a second click on the last node, ends it; Backspace takes the last node
##   back; Esc cancels. A belt that starts or ends on a port is connected to it.
##
## Editing (no route being drawn):
## - a click on a node selects it (Shift adds nodes of the same route); a click on a
##   route's line with Shift splits that segment with a new node;
## - the gizmo of a selected node: drag the diamond on the floor to move it in X and Y
##   (snapping as when drawing), drag the top of its post to raise or lower it;
## - arrows move the selected nodes one grid step (Shift: 1 cm), PageUp / PageDown raise
##   or lower them (10 cm; Shift: 1 cm), [ and ] change the radius; Del removes them;
## - a "Via de empilhadeira" is an edge of the path network (the Rede tool shows it too):
##   its ends are nodes of the network, the nodes between them only shape it;
## - the right panel takes exact X, Y and height, the radius, the type, the drive, the
##   width, and levels the selection or puts it at a constant slope.
class_name EditorTrajetos
extends Node

const BELT_SIMPLE := "EsteiraDesenhada"
const BELT_CHANNELED := "EsteiraCanaletas"
const FLOOR_PATH := "CaminhoPiso"
const VIA := "ViaEmpilhadeira"
const IDS := [BELT_SIMPLE, BELT_CHANNELED, FLOOR_PATH, VIA]
const BELT_HEIGHT := 0.8
const PICK_PIXELS := 12.0
const DRAG_PIXELS := 4.0
const SNAP_METRES := 0.45
const LINE_METRES := 0.5
const HEIGHT_STEP := 0.1
const FINE_STEP := 0.01
const RADIUS_STEP := 0.25
const DRAWING := Color(0.45, 0.95, 0.55)
const ROUTE := Color(0.55, 0.80, 1.0)
const PATH := Color(0.95, 0.85, 0.30)
const SELECTED := Color(1.0, 0.97, 0.60)
const STEEP := Color(1.0, 0.35, 0.25)
const STICK := Color(0.85, 0.88, 0.95, 0.8)
## The curve handles in the middle of the segments of the selected route.
const CURVE := Color(1.0, 0.62, 0.20)
## The node where a belt splits into several (a divert) and where several meet (a merge).
const DIVERT := Color(0.95, 0.45, 0.85)
const MERGE := Color(0.55, 0.65, 1.0)
## The snap under the cursor while drawing, and the dashed alignment guides.
const SNAP_MARK := Color(0.35, 1.0, 0.85)
const GUIDE := Color(0.80, 0.88, 1.0, 0.9)
## On the grid, a point this near the X or the Y of a node already put lines up with it.
const ALIGN_METRES := 0.15
## Chevrons of a belt's direction: every so many metres, this big, at most so many.
const ARROW_STEP := 1.5
const ARROW_SIZE := 0.16
const MAX_ARROWS := 80

var main: Node
var editor: EditorUtsim
var tr: Object
## The tool armed (one of `IDS`).
var mode := BELT_SIMPLE
## The route being drawn: nodes in Godot coordinates (`y` is the height) and radii.
var points := PackedVector3Array()
var radii := PackedFloat64Array()
## Ports where the route being drawn starts and ends (objects to connect).
var start_port := {}
var end_port := {}
## Height of the next node and radius of the next corner.
var draw_z := BELT_HEIGHT
var new_radius := 0.0
## The route tool used last: the Trajeto button and T arm it again.
var last_id := BELT_SIMPLE
var path_width := 1.2
## New forklift ways are two-way.
var via_two_way := true
## Distance (m) of a parallel route; positive is to the left of the way.
var parallel_dist := 1.0
## Fixed slope while drawing: the next node's height follows from its distance in plan.
var grade_on := false
var grade_pct := 5.0
## Angle (degrees) the panel turns the selected route by.
var turn_deg := 15.0
## Distance (m) of the turn handle from the middle of the route.
const TURN_ARM := 1.4
## `UtsimTrajetos.esteiras()` and `caminhos()`.
var belts: Array = []
var paths: Array = []
## Selection: one route (a belt or a path) and some of its nodes.
var sel_name := ""
var sel_path := false
var sel_nodes := PackedInt32Array()
var _press := {}
var _dragging := false
var _drag_at := Vector3.ZERO
var _readout: Label3D
## The labels over the diverts (the rule and, by weight, the share of each branch).
var _divert_labels: Array[Label3D] = []
## The profile of the selected route (`trajeto_perfil.gd`), over the bottom of the view.
var _perfil: TrajetoPerfil
## The length of the next segment being typed (digits and a comma), "" when none.
var typed := ""
## Where the mouse points while drawing (the direction a typed length goes).
var _cursor: Variant = null
## Direction of the route a new one goes on from (its last segment), null when none.
var _start_tangent: Variant = null


func setup(owner_main: Node, owner_editor: EditorUtsim) -> void:
	main = owner_main
	editor = owner_editor
	if ClassDB.class_exists("UtsimTrajetos"):
		tr = ClassDB.instantiate("UtsimTrajetos")
	_readout = Label3D.new()
	_readout.name = "LeituraTrajeto"
	_readout.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	_readout.fixed_size = true
	_readout.no_depth_test = true
	_readout.pixel_size = 0.0006
	_readout.font_size = 26
	_readout.outline_size = 10
	_readout.outline_modulate = Color(0.06, 0.07, 0.09, 0.95)
	_readout.render_priority = 12
	_readout.outline_render_priority = 11
	_readout.visible = false
	add_child(_readout)
	_perfil = TrajetoPerfil.new()
	_perfil.name = "PerfilTrajeto"
	_perfil.visible = false
	_perfil.node_height.connect(_on_profile_height)
	var canvas := editor._box_rect.get_parent() if editor._box_rect != null else null
	if canvas != null:
		canvas.add_child(_perfil)
	else:
		add_child(_perfil)


func doc() -> Object:
	return main.doc


func active() -> bool:
	return editor.tool == "trajeto" and tr != null


static func is_route_tool(id: String) -> bool:
	return id in IDS


func is_path() -> bool:
	return mode in [FLOOR_PATH, VIA]


## The route selected is a forklift way (an edge of the path network).
func _sel_via() -> bool:
	return sel_path and bool(_route(sel_name, true).get("via", false))


## Arms the tool for library entry `id`.
func start(id: String) -> void:
	mode = id if id in IDS else BELT_SIMPLE
	last_id = mode
	_clear_drawing()
	draw_z = 0.0 if is_path() else BELT_HEIGHT
	# Smooth curves by default: the drawing radius starts at the type's minimum.
	new_radius = tr.raio_minimo(mode)
	sync()
	main.set_status(main.T("godot-gd-trajeto-clique_no_chao_para_por", [_label(mode)]))


## After every change of the document.
func sync() -> void:
	if tr == null or doc() == null:
		return
	tr.ligar(doc())
	belts = tr.esteiras()
	paths = tr.caminhos()
	# What the drawing needs of each route, once per change and not on every frame: the
	# point at half its length (handles) and, on a belt, the arrows of its direction.
	for b in belts:
		_measure(b, true)
	for c in paths:
		_measure(c, bool(c.get("via", false)) and not bool(c["two_way"]))
	var r := _route(sel_name, sel_path)
	if r.is_empty():
		_select("", false, PackedInt32Array())
	else:
		var n := (r["nodes"] as PackedVector3Array).size()
		var keep := PackedInt32Array()
		for i in sel_nodes:
			if i < n:
				keep.append(i)
		sel_nodes = keep


func _route(name: String, path: bool) -> Dictionary:
	if name == "":
		return {}
	for r in (paths if path else belts):
		if r["name"] == name:
			return r
	return {}


func _clear_drawing() -> void:
	points = PackedVector3Array()
	radii = PackedFloat64Array()
	start_port = {}
	end_port = {}
	typed = ""
	_start_tangent = null
	_readout.visible = false


func _select(name: String, path: bool, nodes: PackedInt32Array) -> void:
	sel_name = name
	sel_path = path
	sel_nodes = nodes
	if main != null:
		main.on_aisle_selection()


func _num(v: float, digits := 2) -> String:
	return (("%." + str(digits) + "f") % v).replace(".", ",")


func _screen(w: Vector3) -> Variant:
	var cam: Camera3D = main.camera
	if cam.is_position_behind(w):
		return null
	return cam.unproject_position(w)


func _snap(at: Vector3, prev: Variant, skip := "") -> Dictionary:
	if prev != null:
		return tr.encaixe_tangente(at, main.snap_step(), SNAP_METRES, prev, _tangent(), skip)
	return tr.encaixe(at, main.snap_step(), SNAP_METRES, prev, skip)


## The snap of a click or of the cursor while drawing: as `_snap`, but Alt turns it off (the
## node goes where the mouse is) and, on the grid, a point near the X or the Y of a node
## already put lines up with it (`guides`: the nodes it lines up with).
func _snap_draw(at: Vector3, prev: Variant, alt := false) -> Dictionary:
	if alt or Input.is_key_pressed(KEY_ALT):
		return {"at": at, "what": "livre", "object": "", "output": -1}
	var s: Dictionary = _snap(at, prev).duplicate()
	if s["what"] != "grade" and s["what"] != "livre":
		return s
	var q: Vector3 = s["at"]
	var gx: Variant = null
	var gz: Variant = null
	var best_x := ALIGN_METRES
	var best_z := ALIGN_METRES
	for n in points:
		if absf(n.x - q.x) < best_x:
			best_x = absf(n.x - q.x)
			gx = n
		if absf(n.z - q.z) < best_z:
			best_z = absf(n.z - q.z)
			gz = n
	var guides := []
	if gx != null:
		q.x = (gx as Vector3).x
		guides.append(gx)
	if gz != null:
		q.z = (gz as Vector3).z
		guides.append(gz)
	if guides.is_empty():
		return s
	s["at"] = q
	s["what"] = "alinhado"
	s["guides"] = guides
	return s


## The way the route being drawn is going: its last segment, or the route it goes on from.
func _tangent() -> Variant:
	if points.size() >= 2:
		return points[points.size() - 1] - points[points.size() - 2]
	return _start_tangent


## Floor point under the mouse at the drawing height.
func _aim(p: Vector2) -> Variant:
	var at = editor.floor_at(p)
	if at == null:
		return null
	var v: Vector3 = at
	v.y = draw_z
	return v


# ---------------------------------------------------------------------------
# Mouse (called by the editor while the tool is active)
# ---------------------------------------------------------------------------


## The node handle under screen point `p`: {name, path, index, handle ("xy" | "z")}.
func _handle_at(p: Vector2) -> Dictionary:
	var best := {}
	var best_d := PICK_PIXELS
	for path in [false, true]:
		for r in (paths if path else belts):
			var nodes: PackedVector3Array = r["nodes"]
			for i in nodes.size():
				var top: Vector3 = nodes[i]
				var spots := [[top, "z" if top.y > 0.05 else "xy"]]
				if top.y > 0.05:
					spots.append([Vector3(top.x, 0.0, top.z), "xy"])
				for s in spots:
					var sp = _screen(s[0])
					if sp == null:
						continue
					var d: float = (sp as Vector2).distance_to(p)
					# Ways share the nodes of the network: the selected one keeps its ends.
					if best_d == d and best.get("name", "") == sel_name and path == sel_path:
						continue
					if d <= best_d:
						best_d = d
						best = {"name": r["name"], "path": path, "index": i, "handle": s[1]}
			# The curve handles: the middle of each segment of the selected route.
			if r["name"] != sel_name or path != sel_path:
				continue
			var turn_sp = _screen(_middle(r) + Vector3(TURN_ARM, 0.05, 0))
			if turn_sp != null and (turn_sp as Vector2).distance_to(p) <= best_d:
				best_d = (turn_sp as Vector2).distance_to(p)
				best = {"name": r["name"], "path": path, "index": -1, "handle": "girar"}
			var mid_sp = _screen(_middle(r))
			if mid_sp != null and (mid_sp as Vector2).distance_to(p) <= best_d:
				best_d = (mid_sp as Vector2).distance_to(p)
				best = {"name": r["name"], "path": path, "index": -1, "handle": "mover"}
			for i in nodes.size() - 1:
				var sp = _screen(nodes[i].lerp(nodes[i + 1], 0.5))
				if sp == null:
					continue
				var d: float = (sp as Vector2).distance_to(p)
				if d <= best_d:
					best_d = d
					best = {"name": r["name"], "path": path, "index": i, "handle": "curva"}
	return best


func press(p: Vector2, shift: bool) -> void:
	editor._feed()
	if not points.is_empty():
		_add_point(p)
		return
	var h := _handle_at(p)
	if not h.is_empty() and h["handle"] == "girar":
		_press = h.duplicate()
		_press["pos"] = p
		_press["from"] = _middle(_route(h["name"], h["path"]))
		_press["angle"] = 0.0
		_dragging = false
		main.set_status(main.T("godot-gd-trajeto-arraste_em_volta_do_meio", [sel_name]))
		return
	if not h.is_empty() and h["handle"] == "mover":
		_press = h.duplicate()
		_press["pos"] = p
		_press["from"] = _middle(_route(h["name"], h["path"]))
		_dragging = false
		main.set_status(main.T("godot-gd-trajeto-arraste_para_mover_inteiro_r", [sel_name]))
		return
	if not h.is_empty() and h["handle"] == "curva":
		var rc := _route(h["name"], h["path"])
		var ns: PackedVector3Array = rc["nodes"]
		_press = h.duplicate()
		_press["pos"] = p
		_press["from"] = ns[int(h["index"])].lerp(ns[int(h["index"]) + 1], 0.5)
		_dragging = false
		main.set_status(main.T("godot-gd-trajeto-arraste_para_curvar_o_trecho", [int(h["index"]) + 1, sel_name]))
		return
	if not h.is_empty():
		var same: bool = h["name"] == sel_name and h["path"] == sel_path
		if shift and same:
			var nodes := PackedInt32Array(sel_nodes)
			var k := nodes.find(int(h["index"]))
			if k >= 0:
				nodes.remove_at(k)
			else:
				nodes.append(int(h["index"]))
			_select(sel_name, sel_path, nodes)
			return
		# Clicking again the only node selected (in the middle of a belt) starts a divert
		# from it (see `release`).
		var again: bool = same and sel_nodes.size() == 1 and sel_nodes[0] == int(h["index"])
		if not (same and int(h["index"]) in sel_nodes):
			_select(h["name"], h["path"], PackedInt32Array([int(h["index"])]))
		var r := _route(h["name"], h["path"])
		_press = h.duplicate()
		_press["again"] = again
		_press["pos"] = p
		_press["from"] = (r["nodes"] as PackedVector3Array)[int(h["index"])]
		# The ends of other routes held to this one (they go along; Alt lets go of them).
		_press["presas"] = tr.pontas_presas(h["name"], h["path"], int(h["index"]))
		_dragging = false
		_status_node()
		return
	var at = _aim(p)
	if at == null:
		return
	if shift and sel_name != "":
		var seg: Dictionary = tr.trecho_perto(at, LINE_METRES)
		if not seg.is_empty() and seg["name"] == sel_name and seg["path"] == sel_path:
			var r := _route(sel_name, sel_path)
			var nodes: PackedVector3Array = r["nodes"]
			var i := int(seg["index"])
			# The new node at the height the segment has there.
			var a := nodes[i]
			var b := nodes[i + 1]
			var ab := Vector2(b.x - a.x, b.z - a.z)
			var t := clampf(Vector2((at as Vector3).x - a.x, (at as Vector3).z - a.z).dot(ab) / maxf(ab.length_squared(), 1e-9), 0.0, 1.0)
			var q := a.lerp(b, t)
			if tr.inserir_no(sel_name, sel_path, i, q):
				main.after_edit()
				_select(sel_name, sel_path, PackedInt32Array([i + 1]))
				main.set_status(main.T("godot-gd-trajeto-no_acrescentado_em_o_trecho", [sel_name]))
			else:
				main.set_status(main.T("godot-gd-trajeto-nao_acrescentou", [tr.last_error()]))
			return
	# A new route.
	_select("", false, PackedInt32Array())
	_add_point(p)


func _add_point(p: Vector2) -> void:
	var at = _aim(p)
	if at == null:
		main.set_status(main.T("godot-gd-trajeto-aponte_para_o_chao_para"))
		return
	var prev: Variant = points[points.size() - 1] if not points.is_empty() else null
	var s := _snap_draw(at, prev, editor._alt)
	var q: Vector3 = s["at"]
	# A second click on the last node ends the route.
	if not points.is_empty() and q.distance_to(points[points.size() - 1]) < 0.05:
		finish()
		return
	if not (s["what"] in ["porta", "no", "caminho"]):
		q = _graded(q)
		if grade_on:
			draw_z = q.y
	var port := {}
	if s["what"] == "porta":
		port = {"object": s["object"], "output": int(s["output"])}
		# A port at another height (the end of a belt) sets the height.
		draw_z = q.y
	elif s["what"] in ["linha", "no"] and String(s["object"]) != "" and not is_path():
		# On the line or on a middle node of another belt: a T joint (merge at the end,
		# divert at the start).
		port = {"object": s["object"], "output": -1, "line": true}
		draw_z = q.y
	if points.is_empty():
		start_port = port
	end_port = port
	points.append(q)
	radii.append(0.0)
	if points.size() >= 2 and new_radius > 0.0:
		radii[points.size() - 2] = new_radius
	main.set_status(main.T("godot-gd-trajeto-no_em_m_altura_m", [_label(mode), points.size(), _num(q.x), _num(-q.z), _num(q.y), _what(s["what"])]))


## Starts a new route at `at` (the end of another one), snapped like a click there.
func _start_at(at: Vector3) -> void:
	var s := _snap(at, null)
	var q: Vector3 = s["at"]
	_select("", false, PackedInt32Array())
	_clear_drawing()
	draw_z = q.y
	if s["what"] == "porta":
		start_port = {"object": s["object"], "output": int(s["output"])}
	elif s["what"] in ["linha", "no"] and String(s["object"]) != "" and not is_path():
		start_port = {"object": s["object"], "output": -1, "line": true}
	points.append(q)
	radii.append(0.0)
	main.set_status(main.T("godot-gd-trajeto-comeca_em_m_altura_m", [_label(mode), _num(q.x), _num(-q.z), _num(q.y)]))


func _what(w: String) -> String:
	var key: String = {
		"linha": "godot-gd-trajeto-encaixe-linha",
		"porta": "godot-gd-trajeto-encaixe-porta",
		"no": "godot-gd-trajeto-encaixe-no",
		"caminho": "godot-gd-trajeto-encaixe-caminho",
		"tangente": "godot-gd-trajeto-encaixe-tangente",
		"angulo": "godot-gd-trajeto-encaixe-angulo",
		"grade": "godot-gd-trajeto-encaixe-grade",
		"alinhado": "godot-gd-trajeto-encaixe-alinhado",
	}.get(w, "godot-gd-trajeto-encaixe-livre")
	return main.T(key)


func drag(p: Vector2) -> void:
	if _press.is_empty():
		return
	if not _dragging and p.distance_to(_press["pos"]) < DRAG_PIXELS:
		return
	_dragging = true
	var from: Vector3 = _press["from"]
	if _press["handle"] == "z":
		_drag_at = Vector3(from.x, _height_under(p, from), from.z)
	elif _press["handle"] == "girar":
		var at = editor.floor_at(p)
		if at == null:
			return
		var v: Vector3 = (at as Vector3) - from
		# Counter-clockwise seen from above is positive (model +y is Godot -z).
		var deg := rad_to_deg(atan2(-v.z, v.x))
		var step := 1.0 if Input.is_key_pressed(KEY_SHIFT) else 15.0
		_press["angle"] = snappedf(deg, step)
		_drag_at = from + Vector3(cos(deg_to_rad(_press["angle"])), 0, -sin(deg_to_rad(_press["angle"]))) * TURN_ARM
	elif _press["handle"] == "mover":
		var at = editor.floor_at(p)
		if at == null:
			return
		var step: float = main.snap_step()
		var d: Vector3 = (at as Vector3) - Vector3(from.x, 0.0, from.z)
		if step > 0.0:
			d = Vector3(snappedf(d.x, step), 0.0, snappedf(d.z, step))
		_drag_at = from + Vector3(d.x, 0.0, d.z)
	elif _press["handle"] == "curva":
		var at = editor.floor_at(p)
		if at == null:
			return
		var step: float = main.snap_step()
		var v: Vector3 = at
		if step > 0.0:
			v = Vector3(snappedf(v.x, step), 0.0, snappedf(v.z, step))
		_drag_at = Vector3(v.x, from.y, v.z)
	else:
		var at = editor.floor_at(p)
		if at == null:
			return
		var v: Vector3 = at
		v.y = from.y
		var lock := ""
		if Input.is_key_pressed(KEY_CTRL) or Input.is_key_pressed(KEY_META):
			lock = "x" if absf(v.x - from.x) >= absf(v.z - from.z) else "y"
		if lock != "":
			_drag_at = lock_axis(from, v, lock, main.snap_step())
		else:
			# Not onto itself nor onto the ends that go along with it.
			var skip: PackedStringArray = _press.get("presas", PackedStringArray())
			if not _press["path"]:
				skip.append(String(_press["name"]))
			else:
				skip.append_array(_ways_at(String(_press["name"]), from))
			var s := _snap(v, null, "\n".join(skip))
			_drag_at = s["at"]
			if s["what"] != "porta" and s["what"] != "no":
				_drag_at.y = from.y
		_press["lock"] = lock
	var text: String = main.T("godot-gd-trajeto-leitura-posicao", [_num(_drag_at.x), _num(-_drag_at.z), _num(_drag_at.y)])
	if _press["handle"] == "girar":
		text = main.T("godot-gd-trajeto-leitura-girar", [_num(float(_press.get("angle", 0.0)), 0)])
	match String(_press.get("lock", "")):
		"x":
			text += "\n" + main.T("godot-gd-trajeto-leitura-eixo-x")
		"y":
			text += "\n" + main.T("godot-gd-trajeto-leitura-eixo-y")
	var held := (_press.get("presas", PackedStringArray()) as PackedStringArray).size()
	if held > 0 and _press["handle"] in ["xy", "z"]:
		if Input.is_key_pressed(KEY_ALT):
			text += "\n" + main.T("godot-gd-trajeto-leitura-solto")
		else:
			text += "\n" + main.T("godot-gd-trajeto-leitura-presas", [held])
	_readout_at(_drag_at, text, false)


## The forklift way `name` and the others that meet at its node at `at` (they move along with
## it); nothing for a floor path.
func _ways_at(name: String, at: Vector3) -> PackedStringArray:
	var out := PackedStringArray()
	if not bool(_route(name, true).get("via", false)):
		return out
	for r in paths:
		if not bool(r.get("via", false)):
			continue
		var ns: PackedVector3Array = r["nodes"]
		if r["name"] == name or ns[0].distance_to(at) < 0.01 or ns[ns.size() - 1].distance_to(at) < 0.01:
			out.append(String(r["name"]))
	return out


## `to` moved from `from` only along the model's X axis (`axis` "x") or Y axis ("y"), the
## distance on the grid step; the height stays.
static func lock_axis(from: Vector3, to: Vector3, axis: String, step: float) -> Vector3:
	var out := from
	if axis == "x":
		out.x = from.x + (snappedf(to.x - from.x, step) if step > 0.0 else to.x - from.x)
	else:
		out.z = from.z + (snappedf(to.z - from.z, step) if step > 0.0 else to.z - from.z)
	return out


## Height the mouse points at on the vertical plane through `at` that faces the camera.
func _height_under(p: Vector2, at: Vector3) -> float:
	var cam: Camera3D = main.camera
	var o := cam.project_ray_origin(p)
	var d := cam.project_ray_normal(p)
	var n := cam.global_transform.basis.z
	n.y = 0.0
	if n.length() < 1e-4:
		return at.y
	n = n.normalized()
	var den := d.dot(n)
	if absf(den) < 1e-6:
		return at.y
	var t := (at - o).dot(n) / den
	var y := (o + d * t).y
	var step := FINE_STEP if Input.is_key_pressed(KEY_SHIFT) else 0.05
	return maxf(snappedf(y, step), 0.0)


func release(_p: Vector2) -> void:
	if _press.is_empty():
		return
	var pr := _press
	_press = {}
	_readout.visible = false
	if not _dragging:
		# A click (no drag) on the handle in the middle of a segment selects the segment
		# (its two nodes); on the whole-route handles it does nothing.
		if pr["handle"] == "curva":
			var k := int(pr["index"])
			_select(pr["name"], pr["path"], PackedInt32Array([k, k + 1]))
			main.set_status(main.T("godot-gd-trajeto-trecho_de_selecionado_apagar_o", [k + 1, pr["name"]]))
			return
		if pr["handle"] in ["mover", "girar"]:
			return
		# A click (no drag) on the first or last node of a route starts a new one there,
		# as a road goes on from where another one ends.
		var r := _route(pr["name"], pr["path"])
		var n := (r["nodes"] as PackedVector3Array).size() if not r.is_empty() else 0
		var i := int(pr["index"])
		if n > 0 and (i == 0 or i == n - 1):
			var nodes: PackedVector3Array = r["nodes"]
			var tangent: Vector3 = nodes[n - 1] - nodes[n - 2] if i == n - 1 else nodes[0] - nodes[1]
			_start_at(pr["from"])
			_start_tangent = tangent
		elif n > 0 and not pr["path"] and not is_path() and pr.get("again", false):
			# A second click on a middle node of a belt: a belt that diverts from there.
			_start_at(pr["from"])
			main.set_status(main.T("godot-gd-trajeto-desvio-comeca", [pr["name"], i + 1]))
		return
	_dragging = false
	var from: Vector3 = pr["from"]
	var name: String = pr["name"]
	var path: bool = pr["path"]
	var ok: bool
	if pr["handle"] == "girar":
		var a := float(pr.get("angle", 0.0))
		if absf(a) > 1e-6:
			turn_route(a)
		return
	if pr["handle"] == "mover":
		var d: Vector3 = _drag_at - from
		if tr.mover_trajeto(name, path, Vector3(d.x, 0.0, d.z)):
			main.after_edit()
			main.set_status(main.T("godot-gd-trajeto-movido_m_em_x_e", [name, _num(d.x), _num(-d.z)]))
		else:
			main.set_status(main.T("godot-gd-trajeto-nao_moveu", [tr.last_error()]))
		return
	if pr["handle"] == "curva":
		ok = tr.curvar(name, path, int(pr["index"]), _drag_at)
		if ok:
			main.after_edit()
			_select(name, path, PackedInt32Array([int(pr["index"]) + 1]))
			main.set_status(main.T("godot-gd-trajeto-trecho_curvado_no_com_raio", [int(pr["index"]) + 2, _num((_route(name, path)["radii"] as PackedFloat64Array)[int(pr["index"]) + 1])]))
		else:
			main.set_status(main.T("godot-gd-trajeto-nao_curvou", [tr.last_error()]))
		return
	var held := (pr.get("presas", PackedStringArray()) as PackedStringArray).size()
	var alone := Input.is_key_pressed(KEY_ALT)
	if sel_nodes.size() > 1 and int(pr["index"]) in sel_nodes:
		ok = tr.deslocar(name, path, sel_nodes, _drag_at - from)
	elif alone:
		ok = tr.por_no_solto(name, path, int(pr["index"]), _drag_at)
	else:
		ok = tr.por_no(name, path, int(pr["index"]), _drag_at)
	if ok:
		main.after_edit()
		_status_node()
		if held > 0 and not alone:
			main.set_status(main.T("godot-gd-trajeto-no_movido_com_pontas", [name, int(pr["index"]) + 1, held]))
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_moveu", [tr.last_error()]))


# ---------------------------------------------------------------------------
# Keys
# ---------------------------------------------------------------------------


func _unhandled_key_input(event: InputEvent) -> void:
	var k := event as InputEventKey
	if k == null or not k.pressed or not active() or not main.is_editing():
		return
	if k.ctrl_pressed or k.meta_pressed:
		return
	if key(k.keycode, k.shift_pressed):
		get_viewport().set_input_as_handled()


## A key of the tool; true when it was used (scripts call it too).
func key(code: int, shift: bool) -> bool:
	var drawing := not points.is_empty()
	var fine := FINE_STEP if shift else HEIGHT_STEP
	# Typing a length while drawing: digits and a comma, Enter puts the node.
	if drawing:
		var ch := _digit(code)
		if ch != "":
			if ch != "," or not typed.contains(","):
				typed += ch
			main.set_status(main.T("godot-gd-trajeto-comprimento_do_trecho_m_enter", [typed]))
			return true
	match code:
		KEY_ENTER, KEY_KP_ENTER:
			if drawing and typed != "":
				return _place_typed()
			return finish()
		KEY_BACKSPACE:
			if drawing and typed != "":
				typed = typed.left(typed.length() - 1)
				return true
			if drawing:
				_back()
				return true
		KEY_PAGEUP, KEY_PAGEDOWN:
			var dz := fine if code == KEY_PAGEUP else -fine
			if drawing or sel_nodes.is_empty():
				draw_z = maxf(snappedf(draw_z + dz, FINE_STEP), 0.0)
				main.set_status(main.T("godot-gd-trajeto-proximo_no_a_m_de", [_num(draw_z)]))
				return true
			return nudge(Vector3(0, dz, 0))
		KEY_BRACKETLEFT, KEY_BRACKETRIGHT:
			var dr := (0.05 if shift else RADIUS_STEP) * (1.0 if code == KEY_BRACKETRIGHT else -1.0)
			if drawing or sel_nodes.is_empty():
				new_radius = maxf(snappedf(new_radius + dr, 0.05), 0.0)
				main.set_status(main.T("godot-gd-trajeto-raio_das_proximas_curvas_m", [_num(new_radius)]))
				return true
			return _radius_step(dr)
		KEY_R:
			if drawing or sel_name == "":
				return false
			return turn_route(-15.0 if shift else 15.0)
		KEY_LEFT, KEY_RIGHT, KEY_UP, KEY_DOWN:
			if sel_nodes.is_empty() and sel_name != "" and not drawing:
				var st: float = FINE_STEP if shift else (main.snap_step() if main.snap_step() > 0.0 else HEIGHT_STEP)
				var dm := Vector3.ZERO
				match code:
					KEY_LEFT:
						dm.x = -st
					KEY_RIGHT:
						dm.x = st
					KEY_UP:
						dm.z = -st
					KEY_DOWN:
						dm.z = st
				if tr.mover_trajeto(sel_name, sel_path, dm):
					main.after_edit()
				return true
			if sel_nodes.is_empty():
				return false
			var step: float = FINE_STEP if shift else (main.snap_step() if main.snap_step() > 0.0 else HEIGHT_STEP)
			var d := Vector3.ZERO
			match code:
				KEY_LEFT:
					d.x = -step
				KEY_RIGHT:
					d.x = step
				KEY_UP:
					d.z = -step
				KEY_DOWN:
					d.z = step
			return nudge(d)
	return false


## `q` at the height the fixed slope gives it from the last node (when it is on).
func _graded(q: Vector3) -> Vector3:
	if not grade_on or points.is_empty():
		return q
	var last := points[points.size() - 1]
	var run := Vector2(q.x - last.x, q.z - last.z).length()
	q.y = maxf(last.y + grade_pct / 100.0 * run, 0.0)
	return q


static func _digit(code: int) -> String:
	if code >= KEY_0 and code <= KEY_9:
		return str(code - KEY_0)
	if code >= KEY_KP_0 and code <= KEY_KP_9:
		return str(code - KEY_KP_0)
	if code in [KEY_COMMA, KEY_PERIOD, KEY_KP_PERIOD]:
		return ","
	return ""


## The node `typed` metres (3D, along the segment) from the last one, towards the cursor,
## at the height of the next node.
func _place_typed() -> bool:
	var length := typed.replace(",", ".").to_float()
	typed = ""
	var last := points[points.size() - 1]
	var dir := Vector3.RIGHT
	if _cursor != null:
		dir = (_cursor as Vector3) - last
	elif points.size() >= 2:
		dir = last - points[points.size() - 2]
	dir.y = 0.0
	if dir.length() < 1e-6:
		dir = Vector3.RIGHT
	dir = dir.normalized()
	var dz := draw_z - last.y
	var run: float
	if grade_on:
		run = length / sqrt(1.0 + pow(grade_pct / 100.0, 2.0))
		dz = grade_pct / 100.0 * run
		if last.y + dz < 0.0:
			main.set_status(main.T("godot-gd-trajeto-descendo_por_m_o_no", [_num(grade_pct, 1), _num(length)]))
			return true
		draw_z = last.y + dz
	elif length <= absf(dz):
		main.set_status(main.T("godot-gd-trajeto-o_trecho_de_m_nao", [_num(length), _num(draw_z)]))
		return true
	else:
		run = sqrt(length * length - dz * dz)
	var q := last + dir * run
	q.y = draw_z
	points.append(q)
	radii.append(0.0)
	if points.size() >= 2 and new_radius > 0.0:
		radii[points.size() - 2] = new_radius
	end_port = {}
	main.set_status(main.T("godot-gd-trajeto-no_a_m_do_anterior", [_label(mode), points.size(), _num(length)]))
	return true


## Turns the selected route `degrees` about its middle (one undo step).
func turn_route(degrees: float) -> bool:
	if tr.girar_trajeto(sel_name, sel_path, degrees):
		main.after_edit()
		main.set_status(main.T("godot-gd-trajeto-girado_r_gira_de_novo", [sel_name, _num(degrees, 0)]))
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_girou", [tr.last_error()]))
	return true


## The middle of a route: its position for a belt (the middle of the line), the mean of
## the points for a path.
func _middle(r: Dictionary) -> Vector3:
	if r.has("middle"):
		return r["middle"]
	var line: PackedVector3Array = r["line"]
	if line.is_empty():
		return Vector3.ZERO
	# Half the length along the line (the belt stands there and turns about it).
	var total := 0.0
	for k in range(1, line.size()):
		total += line[k].distance_to(line[k - 1])
	var left := total * 0.5
	for k in range(1, line.size()):
		var d := line[k].distance_to(line[k - 1])
		if d >= left and d > 0.0:
			return line[k - 1].lerp(line[k], left / d)
		left -= d
	return line[line.size() - 1]


## Caches on `r` its middle and, on a belt (`arrows`), a chevron every [ARROW_STEP] m
## along its line: `[point, direction]` pairs (the way the items ride).
func _measure(r: Dictionary, arrows: bool) -> void:
	r.erase("middle")
	r["middle"] = _middle(r)
	var out := []
	if arrows:
		var line: PackedVector3Array = r["line"]
		var next := ARROW_STEP * 0.5
		var run := 0.0
		for k in range(1, line.size()):
			var a := line[k - 1]
			var b := line[k]
			var d := a.distance_to(b)
			while d > 0.0 and run + d >= next and out.size() < MAX_ARROWS:
				out.append([a.lerp(b, (next - run) / d), (b - a) / d])
				next += ARROW_STEP
			run += d
	r["arrows"] = out


## Moves the selected nodes by `d` (Godot), one undo step.
func nudge(d: Vector3) -> bool:
	if sel_nodes.is_empty():
		return false
	if tr.deslocar(sel_name, sel_path, sel_nodes, d):
		main.after_edit()
		_status_node()
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_moveu", [tr.last_error()]))
	return true


func _radius_step(dr: float) -> bool:
	var r := _route(sel_name, sel_path)
	if r.is_empty():
		return false
	var rs: PackedFloat64Array = r["radii"]
	for i in sel_nodes:
		tr.por_raio(sel_name, sel_path, i, maxf(rs[i] + dr, 0.0))
	main.after_edit()
	_status_node()
	return true


func _back() -> void:
	points.remove_at(points.size() - 1)
	radii.remove_at(radii.size() - 1)
	if points.is_empty():
		_clear_drawing()
	main.set_status(main.T("godot-gd-trajeto-ultimo_no_desfeito"))


## Ends the route being drawn (Enter, or a second click on the last node).
func finish() -> bool:
	if points.size() < 2:
		return false
	var pts := PackedVector3Array(points)
	var rs := PackedFloat64Array(radii)
	var name: String
	if mode == VIA:
		name = tr.nova_via(pts, rs, via_two_way)
	elif is_path():
		name = tr.novo_caminho(pts, rs, path_width)
	else:
		# From an object or a belt's output end; to an object or a belt's input end.
		var from := ""
		var to := ""
		var from_line := ""
		var to_line := ""
		if not start_port.is_empty() and start_port.get("line", false):
			from_line = start_port["object"]
		elif not start_port.is_empty() and int(start_port["output"]) != 0:
			from = start_port["object"]
		if not end_port.is_empty() and end_port.get("line", false):
			to_line = end_port["object"]
		elif not end_port.is_empty() and int(end_port["output"]) != 1:
			to = end_port["object"]
		name = tr.nova_esteira_t(mode, pts, rs, from, to, from_line, to_line)
	_clear_drawing()
	if name == "":
		main.set_status(main.T("godot-gd-trajeto-nao_criou", [tr.last_error()]))
		return true
	main.after_edit()
	_select(name, is_path(), PackedInt32Array())
	var r := _route(name, is_path())
	if not r.is_empty():
		main.set_status(main.T("godot-gd-trajeto-criado_m", [_label(mode), name, _num(float(r["length"])), "" if is_path() else main.T("godot-gd-passagem-cabem", [_num(float(r["transit"]), 1), int(r["capacity"])])]))
	return true


## Esc: the route being drawn, else the selection; true when there was one.
func cancel() -> bool:
	if not points.is_empty():
		_clear_drawing()
		main.set_status(main.T("godot-gd-trajeto-desenho_cancelado_clique_no_chao"))
		return true
	if sel_name != "":
		_select("", false, PackedInt32Array())
		return true
	return false


## Del: the last node while drawing, else the selected nodes.
func delete_selected() -> bool:
	if not points.is_empty():
		_back()
		return true
	if sel_nodes.is_empty():
		if _sel_via():
			_remove_via()
			return true
		return false
	# Two neighbouring nodes are a segment: ask whether the segment goes (as the panel's
	# button) or the two nodes; Cancelar (or Esc) keeps everything.
	var count := (_route(sel_name, sel_path).get("nodes", PackedVector3Array()) as PackedVector3Array).size()
	if sel_nodes.size() == 2 and absi(sel_nodes[0] - sel_nodes[1]) == 1 and count > 2 and not _sel_via():
		var k := mini(sel_nodes[0], sel_nodes[1])
		main.ask({"name": "Dialogo_ApagarTrecho",
			"title": main.T("godot-gd-trajeto-pergunta-titulo"),
			"text": main.T("godot-gd-trajeto-pergunta-texto", [k + 1, k + 2, sel_name]),
			"buttons": [
				["Dialogo_ApagarTrecho_Sim", main.T("godot-gd-trajeto-pergunta-trecho"), "sim"],
				["Dialogo_ApagarTrecho_Nos", main.T("godot-gd-trajeto-pergunta-nos"), "outra"],
				["Dialogo_ApagarTrecho_Cancelar", main.T("godot-gd-trajeto-pergunta-cancelar"), "voltar"]]},
			_cut_selected_segment, _remove_selected_nodes)
		return true
	_remove_selected_nodes()
	return true


## Takes the selected forklift way out of the network.
func _remove_via() -> void:
	var name := sel_name
	if tr.apagar_via(name):
		_select("", false, PackedInt32Array())
		main.after_edit()
		main.set_status(main.T("godot-gd-trajeto-via_removida", [name]))
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_removeu", [tr.last_error()]))


## The answer "Apagar o trecho" of Del's question: as the panel's button.
func _cut_selected_segment() -> void:
	form("trajeto_apagar_trecho", "")


## Del on the selected nodes: each one goes (a route keeps at least two).
func _remove_selected_nodes() -> void:
	var nodes := Array(sel_nodes)
	nodes.sort()
	nodes.reverse()
	var done := 0
	for i in nodes:
		if tr.tirar_no(sel_name, sel_path, i):
			done += 1
	if done > 0:
		main.after_edit()
		_select(sel_name, sel_path, PackedInt32Array())
		main.set_status(main.T("godot-gd-trajeto-no_s_removido_s", [done]))
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_removeu", [tr.last_error()]))


func _status_node() -> void:
	var r := _route(sel_name, sel_path)
	if r.is_empty() or sel_nodes.is_empty():
		return
	var n: Vector3 = (r["nodes"] as PackedVector3Array)[sel_nodes[0]]
	main.set_status(main.T("godot-gd-trajeto-no_x_y_altura_m", [sel_name, sel_nodes[0] + 1, _num(n.x), _num(-n.z), _num(n.y)]))


# ---------------------------------------------------------------------------
# Right panel (rows of `ui_form.rs`; the edits come back as `form:trajeto_*`)
# ---------------------------------------------------------------------------


## The name of the drawing tool `kind`, in the language of now.
func _label(kind: String) -> String:
	match kind:
		BELT_SIMPLE:
			return main.T("godot-gd-esteira-desenhada")
		BELT_CHANNELED:
			return main.T("godot-gd-esteira-com-canaletas")
		VIA:
			return main.T("godot-gd-via-de-empilhadeira")
	return main.T("godot-gd-caminho-no-piso")


func panel() -> Array:
	var via := _sel_via()
	var rows := [{"kind": "title", "text": _label(mode) if sel_name == "" else main.T("godot-gd-trajeto-via-n", [sel_name]) if via else main.T("godot-gd-trajeto-caminho-n", [sel_name]) if sel_path else main.T("godot-gd-trajeto-esteira-n", [sel_name])}]
	var r := _route(sel_name, sel_path)
	if r.is_empty():
		rows.append({"kind": "help", "text": main.T("godot-gd-trajeto-clique_no_chao_para_por-2")})
		rows.append({"kind": "number", "name": "Trajeto_AlturaDesenho", "label": main.T("godot-gd-trajeto-altura_do_proximo_no_m"), "value": draw_z, "min": 0.0, "max": 30.0, "step": 0.01, "action": "trajeto_altura_desenho"})
		rows.append({"kind": "check", "name": "Trajeto_InclinacaoFixa", "text": main.T("godot-gd-trajeto-inclinacao_fixa_no_proximo_trecho"), "on": grade_on, "action": "trajeto_inclinacao_fixa"})
		rows.append({"kind": "number", "name": "Trajeto_Inclinacao", "label": main.T("godot-gd-trajeto-inclinacao-pct"), "value": grade_pct, "min": -100.0, "max": 100.0, "step": 0.5, "action": "trajeto_inclinacao"})
		rows.append({"kind": "number", "name": "Trajeto_RaioDesenho", "label": main.T("godot-gd-trajeto-raio_das_curvas_m_0"), "value": new_radius, "min": 0.0, "max": 50.0, "step": 0.05, "action": "trajeto_raio_desenho"})
		if mode == VIA:
			rows.append({"kind": "check", "name": "Trajeto_NovasViasMaoDupla", "text": main.T("godot-gd-trajeto-novas_vias_em_mao_dupla"), "on": via_two_way, "action": "trajeto_novas_vias_mao_dupla"})
			rows.append({"kind": "help", "name": "Trajeto_AjudaVia", "text": main.T("godot-gd-trajeto-via-ajuda")})
		elif is_path():
			rows.append({"kind": "number", "name": "Trajeto_LarguraCaminho", "label": main.T("godot-gd-trajeto-largura_do_caminho_m"), "value": path_width, "min": 0.6, "max": 10.0, "step": 0.05, "action": "trajeto_largura_caminho"})
		rows.append({"kind": "info", "name": "Trajeto_Resumo", "text": _counts()})
		rows.append({"kind": "help", "name": "Trajeto_AjudaEncaixe", "text": main.T("godot-gd-trajeto-encaixe-ajuda")})
		return rows
	var nodes: PackedVector3Array = r["nodes"]
	var rs: PackedFloat64Array = r["radii"]
	var info: String = main.T("godot-gd-trajeto-resumo-caminho", [nodes.size(), _num(float(r["length"]))])
	if not sel_path:
		info = main.T("godot-gd-trajeto-resumo-esteira", [nodes.size(), _num(float(r["length"])),
			_num(float(r["transit"]), 1), _num(float(r["speed"])), int(r["capacity"])])
	rows.append({"kind": "info", "name": "Trajeto_Resumo", "text": info})
	rows.append({"kind": "info", "name": "Trajeto_Inclinacao", "text": main.T("godot-gd-trajeto-maior_inclinacao_maximo", [_num(float(r["max_degrees"]), 1), _num(float(r["limit"]), 1)])})
	if r["too_steep"]:
		rows.append({"kind": "warning", "name": "Trajeto_Ingreme", "text": main.T("godot-gd-trajeto-acima-maximo") if not sel_path else main.T("godot-gd-trajeto-via-ingreme") if via else main.T("godot-gd-trajeto-rampa-ingreme")})
	var tight: PackedInt32Array = r.get("tight", PackedInt32Array())
	if not tight.is_empty():
		var at := PackedStringArray()
		for i in tight:
			at.append(str(i + 1))
		rows.append({"kind": "warning", "name": "Trajeto_CurvaFechada", "text": main.T("godot-gd-trajeto-curva-fechada", [", ".join(at), _num(float(r["min_radius"]))])})
	if nodes.size() > 2:
		rows.append({"kind": "button", "name": "Trajeto_Arredondar", "text": main.T("godot-gd-trajeto-arredondar-quinas"), "action": "trajeto_arredondar"})
	rows.append({"kind": "number", "name": "Trajeto_GiroGraus", "label": main.T("godot-gd-trajeto-girar_graus_anti_horario"), "value": turn_deg, "min": -360.0, "max": 360.0, "step": 1.0, "action": "trajeto_giro_graus"})
	rows.append({"kind": "button", "name": "Trajeto_Girar", "text": main.T("godot-gd-trajeto-girar_o_trajeto"), "action": "trajeto_girar"})
	rows.append({"kind": "button", "name": "Trajeto_GirarEsq", "text": main.T("godot-gd-trajeto-girar_15_anti_horario_r"), "action": "trajeto_girar_esq"})
	rows.append({"kind": "button", "name": "Trajeto_GirarDir", "text": main.T("godot-gd-trajeto-girar_15_horario_shift_r"), "action": "trajeto_girar_dir"})
	var partner: String = tr.par_para_juntar(sel_name, sel_path)
	if partner != "":
		rows.append({"kind": "button", "name": "Trajeto_Juntar", "text": main.T("godot-gd-trajeto-juntar_com_num_trajeto_so", [partner]), "action": "trajeto_juntar"})
	rows.append({"kind": "number", "name": "Trajeto_ParaleloDist", "label": main.T("godot-gd-trajeto-paralelo_a_m_a_esquerda"), "value": parallel_dist, "min": -50.0, "max": 50.0, "step": 0.05, "action": "trajeto_paralelo_dist"})
	rows.append({"kind": "button", "name": "Trajeto_Paralelo", "text": main.T("godot-gd-trajeto-desenhar_paralelo"), "action": "trajeto_paralelo"})
	if via:
		rows.append({"kind": "check", "name": "Trajeto_ViaMaoDupla", "text": main.T("godot-tool-panels-mao_dupla"), "on": bool(r["two_way"]), "action": "trajeto_via_mao_dupla"})
		rows.append({"kind": "number", "name": "Trajeto_ViaCapacidade", "label": main.T("godot-tool-panels-capacidade_veiculos_0_sem_controle"), "value": int(r["capacity"]), "min": 0, "max": 100, "step": 1, "action": "trajeto_via_capacidade"})
		rows.append({"kind": "button", "name": "Trajeto_Inverter", "text": main.T("godot-gd-trajeto-inverter_o_sentido"), "enabled": not bool(r["two_way"]), "action": "trajeto_inverter"})
		rows.append({"kind": "button", "name": "Trajeto_ViaExcluir", "text": main.T("godot-gd-trajeto-excluir_a_via"), "action": "trajeto_via_excluir"})
	elif sel_path:
		rows.append({"kind": "check", "name": "Trajeto_Escada", "text": main.T("godot-gd-trajeto-escada_degraus_so_pedestres"), "on": bool(r.get("stair", false)), "action": "trajeto_escada"})
	if sel_path and not via and (nodes[0].y > 0.001 or nodes[nodes.size() - 1].y > 0.001):
		rows.append({"kind": "button", "name": "Trajeto_Rampas", "text": main.T("godot-gd-trajeto-rampas_de_acesso_nas_pontas"), "action": "trajeto_rampas"})
	if not sel_path:
		rows.append({"kind": "choice", "name": "Trajeto_Tipo", "label": main.T("godot-gd-trajeto-tipo"), "items": [[main.T("godot-gd-esteira-simples"), "simples"], [main.T("godot-gd-esteira-com-canaletas"), "canaletas"]], "value": r["style"], "action": "trajeto_tipo"})
		rows.append({"kind": "choice", "name": "Trajeto_Acionamento", "label": main.T("godot-gd-trajeto-acionamento"), "items": [[main.T("godot-gd-motorizada"), "motorizada"], [main.T("godot-gd-roletes-gravidade"), "gravidade"], [main.T("godot-gd-calha"), "calha"]], "value": r["drive"], "action": "trajeto_acionamento"})
		rows.append({"kind": "button", "name": "Trajeto_Inverter", "text": main.T("godot-gd-trajeto-inverter_o_sentido"), "action": "trajeto_inverter"})
		rows.append({"kind": "number", "name": "Trajeto_Largura", "label": main.T("godot-gd-trajeto-largura_m"), "value": snappedf(float(r["width"]), 0.001), "min": 0.1, "max": 3.0, "step": 0.05, "action": "trajeto_largura"})
		rows.append({"kind": "number", "name": "Trajeto_Velocidade", "label": main.T("godot-gd-trajeto-velocidade_m_s"), "value": snappedf(float(r["belt_speed"]), 0.001), "min": 0.001, "max": 100.0, "step": 0.05, "action": "trajeto_velocidade"})
		_divert_rows(rows, r)
	if sel_nodes.size() == 1:
		var i := sel_nodes[0]
		var n := nodes[i]
		rows.append({"kind": "section", "text": main.T("godot-gd-trajeto-no-n", [i + 1])})
		rows.append({"kind": "number", "name": "Trajeto_X", "label": "X (m)", "value": snappedf(n.x, 0.001), "min": -10000.0, "max": 10000.0, "step": 0.01, "action": "trajeto_x"})
		rows.append({"kind": "number", "name": "Trajeto_Y", "label": "Y (m)", "value": snappedf(-n.z, 0.001), "min": -10000.0, "max": 10000.0, "step": 0.01, "action": "trajeto_y"})
		rows.append({"kind": "number", "name": "Trajeto_Z", "label": main.T("godot-gd-trajeto-altura_m"), "value": snappedf(n.y, 0.001), "min": 0.0, "max": 100.0, "step": 0.01, "action": "trajeto_z"})
		if i > 0 and i < nodes.size() - 1:
			rows.append({"kind": "number", "name": "Trajeto_Raio", "label": main.T("godot-gd-trajeto-raio_da_curva_m_0"), "value": snappedf(rs[i], 0.001), "min": 0.0, "max": 100.0, "step": 0.05, "action": "trajeto_raio"})
			if via:
				rows.append({"kind": "button", "name": "Trajeto_Dividir", "text": main.T("godot-gd-trajeto-por_no_da_rede_aqui"), "action": "trajeto_dividir"})
			elif not sel_path:
				rows.append({"kind": "button", "name": "Trajeto_Dividir", "text": main.T("godot-gd-trajeto-dividir_a_esteira_neste_no"), "action": "trajeto_dividir"})
	elif _segment() >= 0:
		var k := _segment()
		rows.append({"kind": "section", "text": main.T("godot-gd-trajeto-trecho-n", [k + 1, k + 2])})
		rows.append({"kind": "number", "name": "Trajeto_ComprimentoTrecho", "label": main.T("godot-gd-trajeto-comprimento-trecho"), "value": snappedf(nodes[k].distance_to(nodes[k + 1]), 0.001), "min": 0.01, "max": 10000.0, "step": 0.01, "action": "trajeto_comprimento_trecho"})
		if not sel_path:
			var times: PackedFloat64Array = r["segment_transit"]
			if k < times.size():
				rows.append({"kind": "info", "name": "Trajeto_PassagemTrecho", "text": main.T("godot-gd-trajeto-passagem-trecho", [_num(times[k], 1)])})
			rows.append({"kind": "number", "name": "Trajeto_VelocidadeTrecho", "label": main.T("godot-gd-trajeto-velocidade-trecho"), "value": snappedf(float(r["belt_speed"]), 0.001), "min": 0.001, "max": 100.0, "step": 0.05, "action": "trajeto_velocidade_trecho"})
			if nodes.size() > 2:
				rows.append({"kind": "help", "text": main.T("godot-gd-trajeto-velocidade-trecho-ajuda")})
	elif sel_nodes.size() > 1:
		rows.append({"kind": "section", "text": main.T("godot-gd-trajeto-nos_selecionados", [sel_nodes.size()])})
	if sel_nodes.size() > 1 or sel_nodes.is_empty():
		rows.append({"kind": "number", "name": "Trajeto_Nivel", "label": main.T("godot-gd-trajeto-nivelar_na_altura_m"), "value": snappedf(nodes[sel_nodes[0]].y if not sel_nodes.is_empty() else nodes[0].y, 0.001), "min": 0.0, "max": 100.0, "step": 0.01, "action": "trajeto_nivelar"})
		rows.append({"kind": "button", "name": "Trajeto_Constante", "text": main.T("godot-gd-trajeto-inclinacao_constante_entre_as_pontas"), "action": "trajeto_constante"})
	if not sel_nodes.is_empty():
		rows.append({"kind": "button", "name": "Trajeto_ExcluirNo", "text": main.T("godot-gd-trajeto-remover_no_s_del"), "enabled": nodes.size() - sel_nodes.size() >= 2, "action": "trajeto_excluir_no"})
	if sel_nodes.size() == 2 and absi(sel_nodes[0] - sel_nodes[1]) == 1 and not via:
		rows.append({"kind": "button", "name": "Trajeto_ApagarTrecho", "text": main.T("godot-gd-trajeto-apagar_o_trecho_entre_os"), "enabled": nodes.size() > 2, "action": "trajeto_apagar_trecho"})
	rows.append({"kind": "help", "text": main.T("godot-gd-trajeto-arraste_o_losango_do_no")})
	return rows


## How many belts, floor paths and forklift ways are drawn.
func _counts() -> String:
	var ways := 0
	for r in paths:
		if bool(r.get("via", false)):
			ways += 1
	var text: String = main.T("godot-gd-trajeto-esteira_s_desenhada_s_caminho", [belts.size(), paths.size() - ways])
	return text if ways == 0 else text + "\n" + main.T("godot-gd-trajeto-vias_na_rede", [ways])


## The divert of the selected belt (two or more outputs): its rule, as in Propriedades,
## and with Weighted one weight per branch with its share; the merge (two or more inputs).
func _divert_rows(rows: Array, r: Dictionary) -> void:
	var outs: PackedStringArray = r.get("outputs", PackedStringArray())
	if outs.size() >= 2:
		rows.append({"kind": "section", "text": main.T("godot-gd-trajeto-desvio-titulo", [outs.size()])})
		var items := [
			[main.T("godot-opcao-primeira-livre"), "FirstAvailable"],
			[main.T("godot-opcao-rodizio"), "RoundRobin"],
			[main.T("godot-opcao-aleatoria"), "Random"],
			[main.T("godot-campo-pesos"), "Weighted"],
		]
		var rule := String(r.get("rule", "FirstAvailable"))
		if rule == "ByLabel":
			items.append([main.T("godot-opcao-por-rotulo"), "ByLabel"])
		elif rule == "Script":
			items.append([main.T("godot-campo-script"), "Script"])
		rows.append({"kind": "choice", "name": "Trajeto_RegraDesvio", "label": main.T("godot-gd-trajeto-regra-desvio"), "items": items, "value": rule, "action": "trajeto_regra_desvio"})
		if rule == "Weighted":
			var w := _weights(r)
			var total := 0.0
			for x in w:
				total += x
			for k in outs.size():
				var pct := 100.0 * w[k] / total if total > 0.0 else 0.0
				rows.append({"kind": "number", "name": "Trajeto_Peso_%d" % (k + 1), "label": main.T("godot-gd-trajeto-peso-saida", [k + 1, outs[k], _num(pct, 0)]), "value": w[k], "min": 0.0, "max": 1000.0, "step": 1.0, "action": "trajeto_peso_%d" % (k + 1)})
		else:
			rows.append({"kind": "help", "text": main.T("godot-gd-trajeto-desvio-ajuda")})
	if int(r.get("inputs", 0)) >= 2:
		rows.append({"kind": "info", "name": "Trajeto_Juncao", "text": main.T("godot-gd-trajeto-juncao-ordem", [int(r["inputs"])])})


## The weights of a divert, one per output (1 where the rule has none).
func _weights(r: Dictionary) -> PackedFloat64Array:
	var outs: PackedStringArray = r.get("outputs", PackedStringArray())
	var w: PackedFloat64Array = r.get("weights", PackedFloat64Array())
	var out := PackedFloat64Array()
	for k in outs.size():
		out.append(w[k] if k < w.size() else 1.0)
	return out


## What the label over a divert says: the rule, and by weight the share of each branch.
func _divert_text(r: Dictionary) -> String:
	match String(r.get("rule", "FirstAvailable")):
		"RoundRobin":
			return main.T("godot-opcao-rodizio")
		"Random":
			return main.T("godot-opcao-aleatoria")
		"ByLabel":
			return main.T("godot-opcao-por-rotulo")
		"Script":
			return main.T("godot-campo-script")
		"Weighted":
			var w := _weights(r)
			var total := 0.0
			for x in w:
				total += x
			var parts := PackedStringArray()
			for x in w:
				parts.append("%s %%" % _num(100.0 * x / total if total > 0.0 else 0.0, 0))
			return " · ".join(parts)
	return main.T("godot-opcao-primeira-livre")


func _divert_label(k: int) -> Label3D:
	while _divert_labels.size() <= k:
		var l := Label3D.new()
		l.name = "DesvioTrajeto_%d" % _divert_labels.size()
		l.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		l.fixed_size = true
		l.no_depth_test = true
		l.pixel_size = 0.0006
		l.font_size = 22
		l.outline_size = 8
		l.modulate = DIVERT.lightened(0.4)
		l.outline_modulate = Color(0.06, 0.07, 0.09, 0.95)
		l.render_priority = 12
		l.outline_render_priority = 11
		l.visible = false
		add_child(l)
		_divert_labels.append(l)
	return _divert_labels[k]


## The diverts and merges of the drawn belts: a diamond at the node, and over a divert
## the label with its rule. Returns how many labels were used.
func _draw_branches(e: EditorUtsim) -> int:
	var used := 0
	for r in belts:
		var nodes: PackedVector3Array = r["nodes"]
		if nodes.size() < 2:
			continue
		if int(r.get("inputs", 0)) >= 2:
			_diamond(e, nodes[0] + Vector3(0, 0.07, 0), 0.30, MERGE)
		if (r.get("outputs", PackedStringArray()) as PackedStringArray).size() >= 2:
			var end := nodes[nodes.size() - 1]
			_diamond(e, end + Vector3(0, 0.08, 0), 0.38, DIVERT)
			var l := _divert_label(used)
			l.position = end + Vector3(0, 0.55, 0)
			l.text = _divert_text(r)
			l.visible = true
			used += 1
	return used


## The range of nodes the level and constant-slope buttons act on: the selected ones, or
## the whole route.
## The segment the two selected neighbouring nodes make (its first node), -1 when none.
func _segment() -> int:
	if sel_nodes.size() == 2 and absi(sel_nodes[0] - sel_nodes[1]) == 1:
		return mini(sel_nodes[0], sel_nodes[1])
	return -1


func _span() -> Array:
	var r := _route(sel_name, sel_path)
	var n := (r["nodes"] as PackedVector3Array).size()
	if sel_nodes.size() < 2:
		return [0, n - 1]
	var a := Array(sel_nodes)
	a.sort()
	return [a[0], a[a.size() - 1]]


## "Editar nós" of the properties panel: the tool of the belt's type, with the belt
## selected (all its nodes, so the arrows and PageUp/PageDown move it whole).
func edit_belt(name: String) -> void:
	sync()
	var r := _route(name, false)
	if r.is_empty():
		main.set_status(main.T("godot-gd-trajeto-nao_e_uma_esteira_desenhada", [name]))
		return
	editor.set_tool("colocar", BELT_CHANNELED if r["style"] == "canaletas" else BELT_SIMPLE)
	var all := PackedInt32Array()
	for i in (r["nodes"] as PackedVector3Array).size():
		all.append(i)
	_select(name, false, all)
	main.set_status(main.T("godot-gd-trajeto-esteira_clique_num_no_para", [name]))


## An edit from the panel (`form:trajeto_<what>:<value>`).
func form(what: String, value: String) -> void:
	var v := value.replace(",", ".").to_float()
	if what == "trajeto_editar":
		edit_belt(value)
		return
	var r := _route(sel_name, sel_path)
	if what.begins_with("trajeto_peso_"):
		if tr.por_peso_desvio(sel_name, what.trim_prefix("trajeto_peso_").to_int() - 1, v):
			main.after_edit()
		else:
			main.set_status(main.T("godot-gd-trajeto-nao_mudou", [tr.last_error()]))
		return
	match what:
		"trajeto_regra_desvio":
			if tr.por_regra_desvio(sel_name, value):
				main.after_edit()
			else:
				main.set_status(main.T("godot-gd-trajeto-nao_mudou", [tr.last_error()]))
			return
		"trajeto_altura_desenho":
			draw_z = maxf(v, 0.0)
			return
		"trajeto_raio_desenho":
			new_radius = maxf(v, 0.0)
			return
		"trajeto_largura_caminho":
			path_width = maxf(v, 0.3)
			return
		"trajeto_novas_vias_mao_dupla":
			via_two_way = value == "1" or value == "true"
			return
		"trajeto_paralelo_dist":
			parallel_dist = v
			return
		"trajeto_inclinacao_fixa":
			grade_on = value == "1" or value == "true"
			main.set_status(main.T("godot-gd-trajeto-inclinacao_fixa", [main.T("godot-gd-ligada") if grade_on else main.T("godot-gd-desligada"), _num(grade_pct, 1)]))
			return
		"trajeto_inclinacao":
			grade_pct = v
			return
	if r.is_empty():
		return
	var ok := true
	var nodes: PackedVector3Array = r["nodes"]
	match what:
		"trajeto_x", "trajeto_y", "trajeto_z":
			if sel_nodes.size() != 1:
				return
			var n := nodes[sel_nodes[0]]
			if what == "trajeto_x":
				n.x = v
			elif what == "trajeto_y":
				n.z = -v
			else:
				n.y = maxf(v, 0.0)
			ok = tr.por_no(sel_name, sel_path, sel_nodes[0], n)
		"trajeto_raio":
			if sel_nodes.size() == 1:
				ok = tr.por_raio(sel_name, sel_path, sel_nodes[0], v)
		"trajeto_tipo":
			ok = tr.por_tipo(sel_name, value)
		"trajeto_acionamento":
			ok = tr.por_acionamento(sel_name, value)
		"trajeto_largura":
			ok = tr.por_largura(sel_name, v)
		"trajeto_velocidade":
			ok = tr.por_velocidade(sel_name, v)
		"trajeto_arredondar":
			var k: int = tr.arredondar_quinas(sel_name, sel_path, maxf(new_radius, float(r["min_radius"])))
			ok = k >= 0
			if ok:
				if k > 0:
					main.after_edit()
				main.set_status(main.T("godot-gd-trajeto-quinas-arredondadas", [k, sel_name]))
				return
		"trajeto_comprimento_trecho":
			if _segment() < 0:
				return
			ok = tr.por_comprimento_trecho(sel_name, sel_path, _segment(), v)
		"trajeto_velocidade_trecho":
			if _segment() < 0 or sel_path or absf(v - float(r["belt_speed"])) < 1e-9:
				return
			var piece: String = tr.velocidade_trecho(sel_name, _segment(), v)
			ok = piece != ""
			if ok:
				main.after_edit()
				_select(piece, false, PackedInt32Array([0, 1]))
				main.set_status(main.T("godot-gd-trajeto-trecho-com-velocidade", [piece, _num(v)]))
				return
		"trajeto_nivelar":
			var s := _span()
			ok = tr.nivelar(sel_name, sel_path, s[0], s[1], v)
		"trajeto_constante":
			var s := _span()
			ok = tr.inclinacao_constante(sel_name, sel_path, s[0], s[1])
		"trajeto_via_mao_dupla":
			ok = tr.por_via(sel_name, value == "1" or value == "true", int(r["capacity"]))
		"trajeto_via_capacidade":
			ok = tr.por_via(sel_name, bool(r["two_way"]), int(v))
		"trajeto_via_excluir":
			_remove_via()
			return
		"trajeto_dividir":
			if sel_nodes.size() == 1 and _sel_via():
				var second: String = tr.dividir_via(sel_name, sel_nodes[0])
				ok = second != ""
				if ok:
					main.after_edit()
					_select(second, true, PackedInt32Array())
					main.set_status(main.T("godot-gd-trajeto-no_da_rede_posto", [String(_route(second, true).get("from", ""))]))
					return
			elif sel_nodes.size() == 1:
				var other: String = tr.dividir(sel_name, sel_nodes[0])
				ok = other != ""
				if ok:
					main.set_status(main.T("godot-gd-trajeto-esteira_dividida", [sel_name, other]))
		"trajeto_excluir_no":
			delete_selected()
			return
		"trajeto_apagar_trecho":
			if sel_nodes.size() != 2:
				return
			ok = tr.apagar_trecho(sel_name, sel_path, mini(sel_nodes[0], sel_nodes[1]))
			if ok:
				main.after_edit()
				_select(sel_name, sel_path, PackedInt32Array())
				main.set_status(main.T("godot-gd-trajeto-trecho_apagado_de", [sel_name]))
				return
		"trajeto_juntar":
			var gone: String = tr.juntar(sel_name, sel_path)
			ok = gone != ""
			if ok and _sel_via():
				# The way takes the name of its new ends.
				main.after_edit()
				_select(gone, true, PackedInt32Array())
				main.set_status(main.T("godot-gd-trajeto-vias_juntadas", [gone]))
				return
			if ok:
				main.after_edit()
				_select(sel_name, sel_path, PackedInt32Array())
				main.set_status(main.T("godot-gd-trajeto-e_viraram_um_trajeto_so", [sel_name, gone]))
				return
		"trajeto_inverter":
			var turned := sel_name
			if _sel_via():
				turned = tr.inverter_via(sel_name)
				ok = turned != ""
			else:
				ok = tr.inverter(sel_name, sel_path)
			if ok:
				var n := (r["nodes"] as PackedVector3Array).size()
				var flipped := PackedInt32Array()
				var sel_path_was := sel_path
				for i in sel_nodes:
					flipped.append(n - 1 - i)
				main.after_edit()
				_select(turned, sel_path_was, flipped)
				main.set_status(main.T("godot-gd-trajeto-agora_corre_no_sentido_contrario", [turned]))
				return
		"trajeto_giro_graus":
			turn_deg = v
			return
		"trajeto_girar":
			turn_route(turn_deg)
			return
		"trajeto_girar_esq":
			turn_route(15.0)
			return
		"trajeto_girar_dir":
			turn_route(-15.0)
			return
		"trajeto_paralelo":
			var other: String = tr.paralelo(sel_name, sel_path, parallel_dist)
			ok = other != ""
			if ok:
				main.after_edit()
				_select(other, sel_path, PackedInt32Array())
				main.set_status(main.T("godot-gd-trajeto-desenhado_a_m_de", [other, _num(parallel_dist), r["name"]]))
				return
		"trajeto_escada":
			ok = tr.por_escada(sel_name, value == "1" or value == "true")
		"trajeto_rampas":
			var k: int = tr.rampas_de_acesso(sel_name)
			ok = k > 0
			if ok:
				main.set_status(main.T("godot-gd-trajeto-rampa_s_de_acesso_de", [k, sel_name]))
		_:
			return
	if ok:
		main.after_edit()
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_mudou", [tr.last_error()]))


# ---------------------------------------------------------------------------
# Drawing (inside the editor's overlay surface)
# ---------------------------------------------------------------------------


## A node dropped in the profile: only its height changes.
func _on_profile_height(index: int, height: float) -> void:
	var r := _route(sel_name, sel_path)
	if r.is_empty():
		return
	var n: Vector3 = (r["nodes"] as PackedVector3Array)[index]
	n.y = height
	if tr.por_no(sel_name, sel_path, index, n):
		main.after_edit()
		_select(sel_name, sel_path, PackedInt32Array([index]))
		main.set_status(main.T("godot-gd-trajeto-no_a_m_de_altura", [sel_name, index + 1, _num(height)]))
	else:
		main.set_status(main.T("godot-gd-trajeto-nao_mudou_a_altura", [tr.last_error()]))


## Shows the profile of the selected route at the bottom of the view.
func _update_profile() -> void:
	var r := _route(sel_name, sel_path)
	if not active() or r.is_empty() or not points.is_empty():
		_perfil.show_route({}, PackedInt32Array())
		return
	var vp := get_viewport().get_visible_rect().size
	_perfil.size = Vector2(minf(560.0, vp.x * 0.45), 180.0)
	_perfil.position = Vector2(300.0, vp.y - _perfil.size.y - 48.0)
	_perfil.title = main.T("godot-gd-trajeto-perfil-titulo", [String(r["name"]), _num(float(r["length"]))])
	_perfil.show_route(r, sel_nodes)


func draw(e: EditorUtsim) -> void:
	_update_profile()
	var used := 0
	if active():
		for r in belts:
			_draw_route(e, r, false)
		for r in paths:
			_draw_route(e, r, true)
		used = _draw_branches(e)
		_draw_drawing(e)
	else:
		_readout.visible = false
	for k in range(used, _divert_labels.size()):
		_divert_labels[k].visible = false


func _draw_route(e: EditorUtsim, r: Dictionary, path: bool) -> void:
	var sel: bool = r["name"] == sel_name and path == sel_path
	var line: PackedVector3Array = r["line"]
	var color := SELECTED if sel else (PATH if path else ROUTE)
	if r["too_steep"]:
		color = STEEP
	# A way is also drawn by the Rede tool (`rede.gd`): over it.
	var lift := Vector3(0, 0.07 if r.get("via", false) else 0.03, 0)
	for i in line.size() - 1:
		e._ribbon(line[i] + lift, line[i + 1] + lift, 0.10 if sel else 0.06, color)
	# Which way the belt runs: chevrons along it, pointing to the exit.
	for a in r.get("arrows", []):
		var at: Vector3 = a[0] + lift + Vector3(0, 0.02, 0)
		var dir: Vector3 = a[1]
		var side := Vector3(-dir.z, 0.0, dir.x).normalized() * ARROW_SIZE
		var tip := at + dir * ARROW_SIZE
		e._ribbon(at - dir * ARROW_SIZE * 0.6 + side, tip, 0.04, color)
		e._ribbon(at - dir * ARROW_SIZE * 0.6 - side, tip, 0.04, color)
	var nodes: PackedVector3Array = r["nodes"]
	var bending: bool = sel and _dragging and _press.get("handle", "") == "curva"
	if sel:
		for i in nodes.size() - 1:
			var mid := nodes[i].lerp(nodes[i + 1], 0.5)
			if bending and i == int(_press["index"]):
				# The bend being dragged: the two legs to the new node.
				e._ribbon(nodes[i] + lift, _drag_at + lift, 0.08, CURVE)
				e._ribbon(_drag_at + lift, nodes[i + 1] + lift, 0.08, CURVE)
				mid = _drag_at
			_diamond(e, mid + Vector3(0, 0.02, 0), 0.16, CURVE)
		var mc := _middle(r)
		var c := mc
		if _dragging and _press.get("handle", "") == "mover":
			var d := _drag_at - c
			for i in line.size() - 1:
				e._ribbon(line[i] + d + lift, line[i + 1] + d + lift, 0.08, DRAWING)
			c = _drag_at
		_square(e, c + Vector3(0, 0.05, 0), 0.28, DRAWING)
		var ring := mc + Vector3(TURN_ARM, 0.05, 0)
		if _dragging and _press.get("handle", "") == "girar":
			ring = _drag_at + Vector3(0, 0.05, 0)
			var a := deg_to_rad(float(_press.get("angle", 0.0)))
			var rot := Basis(Vector3.UP, a)
			for i in line.size() - 1:
				var p0: Vector3 = mc + rot * (line[i] - mc)
				var p1: Vector3 = mc + rot * (line[i + 1] - mc)
				e._ribbon(p0 + lift, p1 + lift, 0.08, CURVE)
		e._ribbon(mc + Vector3(0, 0.05, 0), ring, 0.04, CURVE)
		_ring(e, ring, 0.22, CURVE)
	for i in nodes.size():
		var n := nodes[i]
		if _dragging and sel and not bending and i == int(_press.get("index", -1)):
			n = _drag_at
		var picked := sel and i in sel_nodes
		var c := DRAWING if picked else (SELECTED if sel else Color(0.92, 0.94, 0.98))
		_handle(e, n, 0.30 if picked else 0.18, c)


## A node: a diamond on the floor, a post up to the node and a diamond at its height.
func _handle(e: EditorUtsim, n: Vector3, r: float, color: Color) -> void:
	var floor := Vector3(n.x, 0.06, n.z)
	_diamond(e, floor, r, color)
	if n.y > 0.05:
		_post(e, floor, n, 0.03, STICK)
		_diamond(e, n + Vector3(0, 0.02, 0), r * 0.8, color)


## A small ring on the floor (the turn handle).
func _ring(e: EditorUtsim, c: Vector3, r: float, color: Color) -> void:
	var n := 16
	for k in n:
		var a0 := TAU * k / n
		var a1 := TAU * (k + 1) / n
		e._ribbon(c + Vector3(cos(a0), 0, sin(a0)) * r, c + Vector3(cos(a1), 0, sin(a1)) * r, 0.06, color)


func _square(e: EditorUtsim, c: Vector3, r: float, color: Color) -> void:
	var pts := [c + Vector3(r, 0, r), c + Vector3(-r, 0, r), c + Vector3(-r, 0, -r), c + Vector3(r, 0, -r)]
	for k in [[0, 1, 2], [0, 2, 3]]:
		for j in k:
			e._mesh.surface_set_color(color)
			e._mesh.surface_add_vertex(pts[j])


func _diamond(e: EditorUtsim, c: Vector3, r: float, color: Color) -> void:
	var pts := [c + Vector3(r, 0, 0), c + Vector3(0, 0, r), c + Vector3(-r, 0, 0), c + Vector3(0, 0, -r)]
	for k in [[0, 1, 2], [0, 2, 3]]:
		for j in k:
			e._mesh.surface_set_color(color)
			e._mesh.surface_add_vertex(pts[j])


## A vertical bar from `a` to `b`, `w` wide, facing the camera.
func _post(e: EditorUtsim, a: Vector3, b: Vector3, w: float, color: Color) -> void:
	var cam: Camera3D = main.camera
	var side := cam.global_transform.basis.x
	side.y = 0.0
	side = side.normalized() * w * 0.5
	for v in [a - side, a + side, b + side, a - side, b + side, b - side]:
		e._mesh.surface_set_color(color)
		e._mesh.surface_add_vertex(v)


func _draw_drawing(e: EditorUtsim) -> void:
	if points.is_empty():
		if not _dragging:
			_readout.visible = false
			# Before the first node: where it would snap.
			var first = _aim(e.mouse)
			if sel_name == "" and first != null and not main.over_ui(e.mouse):
				var s0 := _snap_draw(first, null)
				_snap_mark(e, s0, s0["at"], null)
		return
	var pts := PackedVector3Array(points)
	var rs := PackedFloat64Array(radii)
	var cursor: Variant = null
	var sn := {}
	var at = _aim(e.mouse)
	if at != null and not main.over_ui(e.mouse):
		sn = _snap_draw(at, points[points.size() - 1])
		cursor = sn["at"]
	if cursor != null and grade_on:
		cursor = _graded(cursor)
	_cursor = cursor
	# A typed length puts the preview node at that distance.
	if cursor != null and typed != "":
		var l := typed.replace(",", ".").to_float()
		var last := points[points.size() - 1]
		var d := (cursor as Vector3) - last
		d.y = 0.0
		var dz := draw_z - last.y
		if d.length() > 1e-6 and grade_on:
			var run := l / sqrt(1.0 + pow(grade_pct / 100.0, 2.0))
			cursor = last + d.normalized() * run
			cursor.y = maxf(last.y + grade_pct / 100.0 * run, 0.0)
		elif d.length() > 1e-6 and l > absf(dz):
			cursor = last + d.normalized() * sqrt(l * l - dz * dz)
			cursor.y = draw_z
	if cursor != null:
		pts.append(cursor)
		rs.append(0.0)
		if new_radius > 0.0 and rs.size() >= 3:
			rs[rs.size() - 2] = new_radius
	var draft: Dictionary = tr.rascunho(pts, rs, mode)
	var line: PackedVector3Array = draft["line"]
	var steep := false
	var text := ""
	if cursor != null:
		var pv: Dictionary = tr.previa(mode, points[points.size() - 1], cursor)
		steep = pv["too_steep"]
		text = main.T("godot-gd-trajeto-leitura-trecho", [_num(float(pv["length"])),
			_num(float(pv["degrees"]), 1), _num(float(pv["percent"]), 1)])
		text += "\n" + main.T("godot-gd-trajeto-leitura-total", [_num(float(draft["length"])), _num((cursor as Vector3).y)])
		if steep:
			text += "\n" + main.T("godot-gd-trajeto-leitura-acima", [_num(float(pv["limit"]), 1)])
		# The corner being made (at the last node put) tighter than the type's minimum.
		var tight: PackedInt32Array = draft["tight"]
		var k := tight.find(pts.size() - 2)
		if k >= 0:
			text += "\n" + main.T("godot-gd-trajeto-leitura-curva-fechada", [_num((draft["tight_radii"] as PackedFloat64Array)[k]), _num(tr.raio_minimo(mode))])
		if typed != "":
			text = main.T("godot-gd-trajeto-leitura-digitado", [typed]) + "\n" + text
		_readout_at(cursor, text, steep or k >= 0)
	else:
		_readout.visible = false
	var color := STEEP if steep else DRAWING
	for i in line.size() - 1:
		e._ribbon(line[i] + Vector3(0, 0.04, 0), line[i + 1] + Vector3(0, 0.04, 0), 0.12, color)
	if mode == FLOOR_PATH:
		_edges(e, line, path_width, color)
	for p in points:
		_handle(e, p, 0.24, DRAWING)
	if cursor != null:
		_handle(e, cursor, 0.14, color)
		_snap_mark(e, sn, cursor, points[points.size() - 1])


## The snap under the cursor, drawn by kind: a square on a port, a diamond on a node, a T
## on a line, a dash along the direction (the previous segment's or the 15° step), a cross
## on the grid, dashed guides to the nodes it lines up with; nothing when free (Alt).
func _snap_mark(e: EditorUtsim, s: Dictionary, at: Vector3, prev: Variant) -> void:
	var c := at + Vector3(0, 0.1, 0)
	var r := 0.32
	var w := 0.05
	match String(s.get("what", "")):
		"porta":
			var q := [c + Vector3(r, 0, r), c + Vector3(-r, 0, r), c + Vector3(-r, 0, -r), c + Vector3(r, 0, -r)]
			for k in 4:
				e._ribbon(q[k], q[(k + 1) % 4], w, SNAP_MARK)
		"no", "caminho":
			var q2 := [c + Vector3(r, 0, 0), c + Vector3(0, 0, r), c + Vector3(-r, 0, 0), c + Vector3(0, 0, -r)]
			for k in 4:
				e._ribbon(q2[k], q2[(k + 1) % 4], w, SNAP_MARK)
		"linha":
			var cam: Camera3D = main.camera
			var side := cam.global_transform.basis.x
			side.y = 0.0
			side = side.normalized() * r
			var up := Vector3(-side.z, 0.0, side.x)
			e._ribbon(c - side + up, c + side + up, w, SNAP_MARK)
			e._ribbon(c + up, c - up, w, SNAP_MARK)
		"tangente", "angulo":
			if prev != null:
				var d: Vector3 = at - (prev as Vector3)
				d.y = 0.0
				if d.length() > 1e-6:
					d = d.normalized()
					e._ribbon(c - d * r * 1.5, c + d * r * 1.5, w, SNAP_MARK)
					_dashed(e, (prev as Vector3) + Vector3(0, 0.08, 0), c + d * 2.0, 0.03)
		"grade":
			e._ribbon(c - Vector3(r, 0, 0), c + Vector3(r, 0, 0), w, SNAP_MARK)
			e._ribbon(c - Vector3(0, 0, r), c + Vector3(0, 0, r), w, SNAP_MARK)
		"alinhado":
			e._ribbon(c - Vector3(r, 0, 0), c + Vector3(r, 0, 0), w, SNAP_MARK)
			e._ribbon(c - Vector3(0, 0, r), c + Vector3(0, 0, r), w, SNAP_MARK)
			for g in s.get("guides", []):
				var n: Vector3 = g
				# Past the node and past the cursor, so the line reads as a guide.
				var dg := at - n
				dg.y = 0.0
				if dg.length() > 1e-6:
					dg = dg.normalized()
				_dashed(e, n + Vector3(0, 0.08, 0) - dg * 1.0, c + dg * 1.0, 0.04)


## A dashed guide from `a` to `b` (in the editor's mesh, as the rest of the drawing).
func _dashed(e: EditorUtsim, a: Vector3, b: Vector3, width: float) -> void:
	var d := b - a
	var length := d.length()
	if length < 1e-3:
		return
	var dir := d / length
	var s := 0.0
	while s < length:
		var t := minf(s + 0.3, length)
		e._ribbon(a + dir * s, a + dir * t, width, GUIDE)
		s = t + 0.2


func _edges(e: EditorUtsim, line: PackedVector3Array, width: float, color: Color) -> void:
	for i in line.size() - 1:
		var a := line[i]
		var b := line[i + 1]
		var d := b - a
		d.y = 0.0
		if d.length() < 1e-5:
			continue
		var side := Vector3(-d.z, 0, d.x).normalized() * width * 0.5
		e._ribbon(a + side, b + side, 0.04, color)
		e._ribbon(a - side, b - side, 0.04, color)


func _readout_at(at: Vector3, text: String, warn: bool) -> void:
	_readout.visible = true
	_readout.position = at + Vector3(0, 0.6, 0)
	_readout.text = text
	_readout.modulate = STEEP if warn else Color(0.95, 0.97, 1.0)
