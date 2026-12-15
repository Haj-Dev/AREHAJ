import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;

class ApiException implements Exception {
  final int status;
  final String message;
  ApiException(this.status, this.message);

  @override
  String toString() => message;
}

class WorkflowSummary {
  final String id;
  final String name;
  final bool enabled;
  final int version;
  final String? latestRunStatus;

  const WorkflowSummary({
    required this.id,
    required this.name,
    required this.enabled,
    required this.version,
    this.latestRunStatus,
  });

  WorkflowSummary copyWith({bool? enabled}) => WorkflowSummary(
        id: id,
        name: name,
        enabled: enabled ?? this.enabled,
        version: version,
        latestRunStatus: latestRunStatus,
      );

  factory WorkflowSummary.fromJson(Map<String, dynamic> json) =>
      WorkflowSummary(
        id: json['id'] as String,
        name: json['name'] as String,
        enabled: json['enabled'] as bool,
        version: json['version'] as int,
        latestRunStatus: json['latest_run_status'] as String?,
      );
}

class WorkflowRun {
  final String id;
  final String status;
  final String? errorCode;
  final DateTime createdAt;
  final DateTime? startedAt;
  final DateTime? finishedAt;

  const WorkflowRun({
    required this.id,
    required this.status,
    required this.errorCode,
    required this.createdAt,
    required this.startedAt,
    required this.finishedAt,
  });

  factory WorkflowRun.fromJson(Map<String, dynamic> json) => WorkflowRun(
        id: json['id'] as String,
        status: json['status'] as String,
        errorCode: json['error_code'] as String?,
        createdAt: DateTime.parse(json['created_at'] as String),
        startedAt: json['started_at'] == null
            ? null
            : DateTime.parse(json['started_at'] as String),
        finishedAt: json['finished_at'] == null
            ? null
            : DateTime.parse(json['finished_at'] as String),
      );
}

class ApiClient extends http.BaseClient {
  ApiClient._();
  static final ApiClient instance = ApiClient._();

  static const String _override = String.fromEnvironment('API_URL');

  static String get _defaultServer {
    if (_override.isNotEmpty) return _override;
    final host = (!kIsWeb && defaultTargetPlatform == TargetPlatform.android)
        ? '10.0.2.2'
        : 'localhost';
    return 'http://$host:8080';
  }

  String? _serverUrl;

  String get serverUrl => _serverUrl ?? _defaultServer;

  void setServer(String input) {
    var s = input.trim();
    if (s.isEmpty) {
      _serverUrl = null;
      return;
    }
    if (!s.startsWith('http://') && !s.startsWith('https://')) {
      s = 'http://$s';
    }
    while (s.endsWith('/')) {
      s = s.substring(0, s.length - 1);
    }
    _serverUrl = s;
  }

  String get baseUrl => '$serverUrl/api/v1';

  final http.Client _inner = http.Client();
  String? _cookie;

  bool get isLoggedIn => _cookie != null;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (_cookie != null) request.headers['cookie'] = _cookie!;
    final res = await _inner.send(request);

    final setCookie = res.headers['set-cookie'];
    if (setCookie != null) {
      final pair = setCookie.split(';').first;
      final value = pair.substring(pair.indexOf('=') + 1);
      final removed = value.isEmpty || setCookie.contains('Max-Age=0');
      _cookie = removed ? null : pair;
    }
    return res;
  }

  Future<http.Response> _call(
    String method,
    String path, [
    Map<String, dynamic>? body,
  ]) async {
    final req = http.Request(method, Uri.parse('$baseUrl$path'))
      ..headers['Content-Type'] = 'application/json';
    if (body != null) req.body = jsonEncode(body);

    final res = await send(req)
        .then(http.Response.fromStream)
        .timeout(const Duration(seconds: 8));
    if (res.statusCode < 200 || res.statusCode >= 300) {
      throw ApiException(
        res.statusCode,
        res.body.isNotEmpty ? res.body : 'Error ${res.statusCode}',
      );
    }
    return res;
  }

  Future<void> register(String email, String password) =>
      _call('POST', '/user/register', {'email': email, 'password': password});

  Future<void> login(String email, String password) =>
      _call('POST', '/user/login', {'email': email, 'password': password});

  Future<void> logout() async {
    await _call('POST', '/user/logout');
    _cookie = null;
  }

  Future<void> deleteMe() async {
    await _call('DELETE', '/user/delete_me');
    _cookie = null;
  }

  Future<List<WorkflowSummary>> listWorkflows() async {
    final response = await _call('GET', '/workflows');
    final decoded = jsonDecode(response.body);
    if (decoded is! List<dynamic>) {
      throw const FormatException('Expected a workflow list');
    }

    return decoded.map((item) {
      if (item is! Map<String, dynamic>) {
        throw const FormatException('Expected a workflow object');
      }
      return WorkflowSummary.fromJson(item);
    }).toList(growable: false);
  }

  Future<void> setWorkflowEnabled(String id, bool enabled) async {
    await _call('PATCH', '/workflows/$id', {'enabled': enabled});
  }

  Future<List<WorkflowRun>> listWorkflowRuns(String id) async {
    final response = await _call(
      'GET',
      '/workflows/${Uri.encodeComponent(id)}/runs',
    );
    final decoded = jsonDecode(response.body);
    if (decoded is! List<dynamic>) {
      throw const FormatException('Expected a workflow run list');
    }

    return decoded.map((item) {
      if (item is! Map<String, dynamic>) {
        throw const FormatException('Expected a workflow run object');
      }
      return WorkflowRun.fromJson(item);
    }).toList(growable: false);
  }
}
